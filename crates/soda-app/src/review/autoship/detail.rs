//! The panel for one row: its quarters, its rule and what is written.

use gpui_kit::{
    AppContext, Context, Div, Entity, EventEmitter, IntoElement, ParentElement, Render,
    SharedString, Styled, Subscription, Window,
    component::{
        ActiveTheme, Selectable, Sizable,
        button::{Button, ButtonVariants},
        h_flex,
        searchable_list::SearchableListItem,
        select::{SearchableVec, Select, SelectEvent, SelectState},
        v_flex,
    },
    div,
    prelude::FluentBuilder,
    px,
};
use soda_core::{AutoshipRow, ByHand, Decision, MatchKey, PriceBasis, Quarter, QueryResult, Rule};

use super::table::state_tag;
use crate::{
    session::{Line, Session, State, basis_text, key_text},
    text,
};

/// The user decided for the row at a position.
#[derive(Debug, Clone)]
pub(super) struct Decided(pub(super) usize, pub(super) Decision);

/// A key to choose, with its text.
#[derive(Debug, Clone)]
pub(super) struct KeyItem {
    title: SharedString,
    key: MatchKey,
}

impl SearchableListItem for KeyItem {
    type Value = MatchKey;

    fn title(&self) -> SharedString {
        self.title.clone()
    }

    fn value(&self) -> &MatchKey {
        &self.key
    }
}

/// What the panel shows of its row.
pub(super) struct Shown {
    index: usize,
    row: AutoshipRow,
    line: Line,
    quarter: Quarter,
    /// Workbook and query amounts of each quarter.
    quarters: Vec<(Quarter, SharedString, SharedString)>,
}

impl Shown {
    /// The row at a position.
    pub(super) fn new(session: &Session, index: usize) -> Option<Self> {
        let row = session.rows().get(index)?.clone();
        let line = session.lines().get(index)?.clone();
        let rule = line.decision.as_ref().and_then(|decision| match decision {
            Decision::Use(rule) => Some(rule),
            Decision::Skip => None,
        });
        let quarter = session.quarter();
        let quarters = (1..=4)
            .filter_map(|number| Quarter::new(quarter.year(), number))
            .map(|quarter| {
                let query = rule.and_then(|rule| session.query().total(rule, quarter));
                (
                    quarter,
                    text::amount_or_dash(row.figure(quarter).amount()).into(),
                    text::amount_or_dash(query).into(),
                )
            })
            .collect();
        Some(Self {
            index,
            row,
            line,
            quarter,
            quarters,
        })
    }
}

/// The panel.
pub(super) struct Detail {
    keys: Entity<SelectState<SearchableVec<KeyItem>>>,
    shown: Option<Shown>,
    _on_key: Subscription,
}

impl EventEmitter<Decided> for Detail {}

impl Detail {
    pub(super) fn new(query: &QueryResult, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let items: Vec<KeyItem> = query
            .keys()
            .into_iter()
            .map(|key| KeyItem {
                title: key_text(&key).into(),
                key,
            })
            .collect();
        let keys = cx.new(|cx| {
            SelectState::new(SearchableVec::new(items), None, window, cx).searchable(true)
        });
        let on_key = cx.subscribe(&keys, |this, _, event, cx| {
            let SelectEvent::Confirm(Some(key)) = event else {
                return;
            };
            let basis = this.rule().map_or(PriceBasis::Sales, |rule| rule.basis);
            this.decide(
                Decision::Use(Rule {
                    key: key.clone(),
                    basis,
                }),
                cx,
            );
        });
        Self {
            keys,
            shown: None,
            _on_key: on_key,
        }
    }

    /// Shows a row, or nothing.
    pub(super) fn show(
        &mut self,
        shown: Option<Shown>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.shown = shown;
        let key = self.rule().map(|rule| rule.key.clone());
        self.keys.update(cx, |keys, cx| match key {
            Some(key) => keys.set_selected_value(&key, window, cx),
            None => keys.set_selected_index(None, window, cx),
        });
        cx.notify();
    }

    fn rule(&self) -> Option<&Rule> {
        match self.shown.as_ref()?.line.decision.as_ref()? {
            Decision::Use(rule) => Some(rule),
            Decision::Skip => None,
        }
    }

    fn decide(&self, decision: Decision, cx: &mut Context<Self>) {
        if let Some(shown) = &self.shown {
            cx.emit(Decided(shown.index, decision));
        }
    }

    fn rule_section(&self, shown: &Shown, cx: &mut Context<Self>) -> Div {
        let rule = self.rule().cloned();
        let bases = [
            ("detail-basis-sales", PriceBasis::Sales),
            ("detail-basis-list", PriceBasis::List),
            ("detail-basis-net1", PriceBasis::Net1),
        ]
        .map(|(id, basis)| {
            let rule = rule.clone();
            Button::new(id)
                .small()
                .label(basis_text(basis))
                .selected(rule.as_ref().is_some_and(|rule| rule.basis == basis))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(rule) = rule.clone() {
                        this.decide(Decision::Use(Rule { basis, ..rule }), cx);
                    }
                }))
        });
        let unconfirmed = shown.line.state == State::Unconfirmed;
        let suggested = shown.line.decision.clone();
        section("Rule", cx)
            .child(
                Select::new(&self.keys)
                    .id("detail-key")
                    .placeholder("Choose a manufacturer or supplier")
                    .search_placeholder("Search")
                    .accessibility_label("Rule"),
            )
            .when(rule.is_some(), |section| {
                section.child(h_flex().gap_2().children(bases))
            })
            .child(
                h_flex()
                    .gap_2()
                    .when_some(suggested.filter(|_| unconfirmed), |buttons, suggested| {
                        let label = match suggested {
                            Decision::Use(_) => "Confirm rule",
                            Decision::Skip => "Confirm: don't fill",
                        };
                        buttons.child(
                            Button::new("detail-confirm")
                                .primary()
                                .label(label)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.decide(suggested.clone(), cx);
                                })),
                        )
                    })
                    .when(
                        !matches!(shown.line.decision, Some(Decision::Skip)),
                        |buttons| {
                            buttons.child(
                                Button::new("detail-skip")
                                    .label("Don't fill this row")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.decide(Decision::Skip, cx);
                                    })),
                            )
                        },
                    ),
            )
    }
}

/// A titled part of the panel.
fn section(title: &'static str, cx: &Context<Detail>) -> Div {
    v_flex()
        .gap_2()
        .child(div().text_color(cx.theme().muted_foreground).child(title))
}

/// The amounts of all four quarters.
fn quarter_section(shown: &Shown, cx: &Context<Detail>) -> Div {
    let line = |name: SharedString, workbook: SharedString, query: SharedString| {
        h_flex()
            .py_1()
            .px_2()
            .child(div().w(px(72.)).child(name))
            .child(div().flex_1().text_right().child(workbook))
            .child(div().flex_1().text_right().child(query))
    };
    section("Quarters", cx).child(
        v_flex()
            .child(
                line("".into(), "Workbook".into(), "Query".into())
                    .text_color(cx.theme().muted_foreground),
            )
            .children(shown.quarters.iter().map(|(quarter, workbook, query)| {
                line(
                    text::quarter(*quarter).into(),
                    workbook.clone(),
                    query.clone(),
                )
                .when(*quarter == shown.quarter, |line| {
                    line.bg(cx.theme().accent).rounded(cx.theme().radius)
                })
            })),
    )
}

/// What the tick means for a row that is not in the query.
const NO_SALES: &str = "If you checked that there were none, tick the row: the cell gets a 0. An \
                        empty cell means not checked.";

/// What the user should know about the row, most important first.
fn hints(shown: &Shown) -> Vec<String> {
    let amount = || {
        let amount = shown.line.proposal.as_ref().and_then(|p| p.amount);
        text::amount_or_dash(amount)
    };
    let mut hints = Vec::new();
    match shown.line.state {
        State::NoRule => {
            hints.push("Nothing in the query fits. Choose a rule or don't fill the row.".into());
            if shown.line.new_figure().is_some() {
                hints.push(NO_SALES.into());
            }
        }
        State::Unconfirmed => hints.push(match shown.line.decision {
            Some(Decision::Skip) => "Another row already takes these sales, and this row has no \
                                     figures. It probably stays empty."
                .into(),
            _ => {
                "This rule is a suggestion. Compare the quarters, then confirm or change it.".into()
            }
        }),
        State::Twice => hints.push(
            "Another row takes the same sales, so they would count twice. Tick the row only if \
             that is right."
                .into(),
        ),
        State::ByHand(ByHand::Split) => hints.push(format!(
            "The amount is split between two currencies. Enter it in Excel; the query's total is \
             {}.",
            amount()
        )),
        State::ByHand(ByHand::Protected) => hints.push(format!(
            "The cell has a formula or a text that the app doesn't replace. The query's total is \
             {}.",
            amount()
        )),
        State::ByHand(ByHand::NoRates) => hints.push(format!(
            "The workbook has no {} rates for this quarter. The query's total is {}.",
            shown.row.currency,
            amount()
        )),
        State::Missing => hints.push("The query has no sales for this quarter.".into()),
        State::NoSales => {
            hints.push("The query has no sales for this quarter.".into());
            hints.push(NO_SALES.into());
        }
        State::Ready | State::Differs | State::Same | State::Skipped => {}
    }
    if let Some(proposal) = &shown.line.proposal {
        if !proposal.missing_rates.is_empty() {
            hints.push(format!(
                "Rates missing in the workbook: {}. The figure changes once they are entered.",
                text::months(&proposal.missing_rates)
            ));
        }
        for quarter in &proposal.unconverted {
            hints.push(format!(
                "{} is a plain number, but the row is in {}. It may be unconverted euros.",
                text::quarter(*quarter),
                shown.row.currency
            ));
        }
        if !proposal.drifts.is_empty() {
            let quarters: Vec<String> = proposal
                .drifts
                .iter()
                .map(|drift| text::quarter(drift.quarter))
                .collect();
            hints.push(format!(
                "Differs from the query in {}. The app doesn't change earlier quarters.",
                quarters.join(", ")
            ));
        }
    }
    hints
}

impl Render for Detail {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let panel = v_flex().size_full().p_4().gap_5();
        let Some(shown) = &self.shown else {
            return panel.child(
                div()
                    .text_color(cx.theme().muted_foreground)
                    .child("Click a row to see its quarters and its rule."),
            );
        };
        let written = shown
            .line
            .new_figure()
            .filter(|_| shown.line.ticked)
            .map(text::figure);
        panel
            .child(
                v_flex()
                    .gap_1()
                    .child(
                        h_flex()
                            .justify_between()
                            .child(div().text_lg().child(shown.row.supplier.clone()))
                            .child(state_tag(shown.line.state)),
                    )
                    .child(div().text_color(cx.theme().muted_foreground).child(format!(
                        "{} · row {} · {}",
                        shown.row.key.description, shown.row.row, shown.row.currency
                    ))),
            )
            .children(hints(shown).into_iter().map(|hint| div().child(hint)))
            .child(quarter_section(shown, cx))
            .child(self.rule_section(shown, cx))
            .when_some(written, |panel, written| {
                panel.child(section("Will be written", cx).child(written))
            })
    }
}

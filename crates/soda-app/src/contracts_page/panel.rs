//! What the page shows about the selected line.

use std::collections::BTreeSet;

use gpui_kit::{
    Context, Div, InteractiveElement, IntoElement, ParentElement, Styled,
    base::TestSupportExt,
    component::{
        ActiveTheme, Disableable, Sizable,
        button::{Button, ButtonVariants},
        h_flex,
        input::Input,
        select::Select,
        v_flex,
    },
    div,
    prelude::FluentBuilder,
};
use soda_core::{ContractCondition, ContractRow, MatchedRow, Matching};

use super::{
    ContractsPage,
    table::{aspect_name, name, row_name},
};
use crate::{
    contracts::{ContractItem, ContractTab},
    entries_page::EntriesView,
    text,
};

impl ContractsPage {
    pub(super) fn panel(&self, cx: &Context<Self>) -> Div {
        let muted = cx.theme().muted_foreground;
        let list = self.list(cx);
        let panel = v_flex().p_4().gap_3();
        let found = match self.selected {
            Some(ContractItem::Condition(index)) => {
                let condition = list.condition(index);
                condition.map(|condition| self.condition_panel(panel, index, condition, cx))
            }
            Some(ContractItem::Row(row)) => list.row(row).map(|row| {
                panel
                    .child(div().text_base().child(row_name(row)))
                    .child(div().text_color(muted).child(row_line(row)))
                    .child(
                        "This contract does not mention it. It may come from another contract, or \
                         it is no longer agreed.",
                    )
                    .children(self.settle_button(cx))
            }),
            Some(ContractItem::Text(index)) => {
                let text = list
                    .contract()
                    .and_then(|contract| contract.to_read.get(index));
                text.map(|text| {
                    panel
                        .child(div().text_base().child("Please read this yourself"))
                        .child(text.clone())
                        .child(div().text_color(muted).child(
                            "It has a percentage or an amount, and the app cannot tell whether \
                             Excel has it.",
                        ))
                })
            }
            None => None,
        };
        found.unwrap_or_else(|| {
            v_flex()
                .p_4()
                .text_color(muted)
                .child("Select a line to see the contract's words next to the workbook.")
        })
    }

    /// Leads to what becomes of the rows that a signed contract does not
    /// have.
    fn settle_button(&self, cx: &Context<Self>) -> Option<Div> {
        let list = self.list(cx);
        let contract = list.contract().filter(|own| own.supplement.is_none())?;
        let is_signed = !list.is_unsigned() && !contract.terms.is_empty();
        is_signed.then(|| {
            h_flex().child(
                Button::new("contracts-settle")
                    .label("Cancel or delete such rows…")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.entries.update(cx, EntriesView::unselect);
                        this.show_entries(cx);
                    })),
            )
        })
    }

    /// What has to be reached first.
    fn limit_line(condition: &ContractCondition, cx: &Context<Self>) -> Option<impl IntoElement> {
        let limit = condition.term.limit.as_ref()?;
        let line = div()
            .id("contracts-limit")
            .test_support()
            .text_color(cx.theme().warning)
            .child(format!(
                "It is only granted under a condition. If that is a volume, type for example \
                 \"from 1,000,000: 5,000\" in \"Grants\". The contract says: {limit}"
            ));
        Some(line)
    }

    fn condition_panel(
        &self,
        panel: Div,
        index: usize,
        condition: &ContractCondition,
        cx: &Context<Self>,
    ) -> Div {
        let theme = cx.theme();
        let (muted, warning) = (theme.muted_foreground, theme.warning);
        let list = self.list(cx);
        let words = v_flex()
            .id("contracts-words")
            .test_support()
            .gap_1()
            .text_color(muted)
            .children(condition.term.words.clone());
        let panel = panel
            .child(div().text_base().child(name(condition)))
            .child(words)
            .children(self.columns_part(condition, cx))
            .children(Self::limit_line(condition, cx))
            .when(condition.term.own_period, |panel| {
                panel.child(div().text_color(warning).child(
                    "A footnote gives it a period of its own. Read there how long it is valid.",
                ))
            });
        let panel = match &condition.matching {
            Matching::Rows(rows) => {
                let several = rows.len() > 1;
                panel.children(rows.iter().filter_map(|matched| {
                    let row = list.row(matched.row)?;
                    Some(
                        Self::matched_row(index, condition, matched, row, several, cx)
                            .children(self.row_steps(condition, matched, row, cx)),
                    )
                }))
            }
            Matching::Choose(rows) => {
                let rows = rows.iter().enumerate().filter_map(|(place, row)| {
                    let row = list.row(*row)?;
                    let member = row.member();
                    Some(
                        v_flex()
                            .gap_1()
                            .child(
                                h_flex().child(
                                    Button::new(("contracts-choose", place))
                                        .label(row_name(row))
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.set_row(index, &member, true, window, cx);
                                        })),
                                ),
                            )
                            .child(div().text_color(muted).child(row_line(row))),
                    )
                });
                let rows: Vec<_> = rows.collect();
                panel
                    .child(div().text_color(warning).child(
                        "Which row is it? The app does not guess. If it is split over several \
                         rows, choose one and add the others.",
                    ))
                    .children(rows)
                    .child(
                        div()
                            .text_color(muted)
                            .child("If it is none of them, it needs a row of its own:"),
                    )
                    .child(self.enter_steps(index, condition, cx))
            }
            Matching::None => panel
                .child(
                    div()
                        .text_color(warning)
                        .child("The workbook has no row that fits."),
                )
                .child(self.enter_steps(index, condition, cx)),
        };
        let another = self.row.as_ref().map(|(state, _)| {
            h_flex()
                .gap_3()
                .child(div().flex_none().text_color(muted).child("Add a row"))
                .child(
                    div().flex_1().min_w_0().child(
                        Select::new(state)
                            .id("contracts-row")
                            .placeholder("Choose")
                            .search_placeholder("Search")
                            .accessibility_label("Add a row"),
                    ),
                )
        });
        // Until the user chose, the app has already looked.
        let again = list.is_chosen(condition).then(|| {
            Button::new("contracts-again")
                .ghost()
                .small()
                .label("Let the app look again")
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.save_rows(index, &BTreeSet::new(), window, cx);
                }))
        });
        panel
            .children(another)
            .children(again.map(|again| h_flex().child(again)))
            .children(self.decision(index, condition, cx))
    }

    /// A row's values next to the contract's.
    fn matched_row(
        index: usize,
        condition: &ContractCondition,
        matched: &MatchedRow,
        row: &ContractRow,
        several: bool,
        cx: &Context<Self>,
    ) -> Div {
        let theme = cx.theme();
        let (muted, warning) = (theme.muted_foreground, theme.warning);
        let line = |name: String, contract: String, workbook: String| {
            h_flex()
                .gap_3()
                .items_start()
                .child(div().w_24().flex_none().child(name))
                .child(div().flex_1().min_w_0().child(contract))
                .child(div().flex_1().min_w_0().child(workbook))
        };
        let head = line(String::new(), "Contract".to_owned(), "Excel".to_owned());
        let differences = matched.differences.iter().map(|found| {
            line(
                aspect_name(found.aspect).to_owned(),
                found.contract.clone(),
                found.workbook.clone(),
            )
            .text_color(warning)
        });
        let member = row.member();
        let remove = several.then(|| {
            Button::new(("contracts-remove", matched.row))
                .ghost()
                .small()
                .label("Remove")
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.set_row(index, &member, false, window, cx);
                }))
        });
        let unclear: Vec<&str> = matched.unclear.iter().copied().map(aspect_name).collect();
        v_flex()
            .gap_1()
            .pt_3()
            .border_t_1()
            .border_color(theme.border)
            .child(
                h_flex()
                    .gap_3()
                    .child(div().flex_1().min_w_0().child(row_name(row)))
                    .children(remove),
            )
            .child(
                div()
                    .text_color(muted)
                    .child(format!("Row {} · {}", row.row, row_line(row))),
            )
            .map(|part| {
                if !matched.differences.is_empty() {
                    part.child(head.text_color(muted)).children(differences)
                } else if unclear.is_empty() {
                    part.child(format!("Same as the contract: {}", condition.term.offer))
                } else {
                    part
                }
            })
            .when(!unclear.is_empty(), |part| {
                let text = format!(
                    "Not stated clearly, so not compared: {}",
                    unclear.join(", ")
                );
                part.child(div().text_color(warning).child(text))
            })
    }

    /// Where the user says that a difference is fine.
    fn decision(
        &self,
        index: usize,
        condition: &ContractCondition,
        cx: &Context<Self>,
    ) -> Option<Div> {
        let list = self.list(cx);
        if let Some(note) = list.note(condition) {
            let on = format!("Accepted on {}", text::day(note.day));
            let undo = Button::new("contracts-undo")
                .label("Take back")
                .on_click(cx.listener(move |this, _, _, cx| this.undo(index, cx)));
            return Some(
                v_flex()
                    .gap_2()
                    .child(div().text_color(cx.theme().muted_foreground).child(on))
                    .child(note.note.clone())
                    .child(h_flex().child(undo)),
            );
        }
        let is_open = list.tab_of(condition) == ContractTab::Open;
        if !is_open || list.findings(condition).is_none() {
            return None;
        }
        let empty = self.note.read(cx).value().trim().is_empty();
        let accept = Button::new("contracts-accept")
            .label("Accept")
            .disabled(empty)
            .on_click(cx.listener(move |this, _, _, cx| this.accept(index, cx)));
        Some(
            v_flex()
                .gap_2()
                .child(div().text_color(cx.theme().muted_foreground).child(
                    "Correct it in Excel, or accept it. It comes back if one of the values \
                     changes.",
                ))
                .child(
                    h_flex()
                        .gap_2()
                        .child(
                            div()
                                .id("contracts-note")
                                .test_support()
                                .flex_1()
                                .child(Input::new(&self.note)),
                        )
                        .child(accept),
                ),
        )
    }
}

/// What a row grants and what it is matched with.
fn row_line(row: &ContractRow) -> String {
    let offer = row.offer.as_ref();
    let offer = offer.map_or_else(|| "unclear discount".to_owned(), ToString::to_string);
    if row.identifier.is_empty() {
        format!("{offer} · {}", row.currency)
    } else {
        format!("{offer} · {} · {}", row.currency, row.identifier)
    }
}

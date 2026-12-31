//! The fields of a new condition.

use gpui_kit::{
    AppContext, Context, Div, Entity, InteractiveElement, ParentElement, SharedString, Styled,
    Subscription, Window,
    base::TestSupportExt,
    component::{
        ActiveTheme, Selectable, Sizable,
        button::Button,
        h_flex,
        input::{Input, InputEvent, InputState},
        searchable_list::SearchableListItem,
        select::{SearchableVec, Select, SelectEvent, SelectState},
        v_flex,
    },
    div,
};
use soda_core::{EntryBook, EntryDraft, EntryField, EntryProblem, Span};
use soda_store::SavedEntry;

use super::EntriesView;
use crate::{entries::EntryList, ticket_link::opens};

/// Something to choose, with the fields it fills in.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Choice {
    title: SharedString,
    values: Vec<(EntryField, String)>,
}

impl SearchableListItem for Choice {
    type Value = Vec<(EntryField, String)>;

    fn title(&self) -> SharedString {
        self.title.clone()
    }

    fn value(&self) -> &Self::Value {
        &self.values
    }
}

/// True if a condition overwrites the row that has its number.
fn keeps_number(draft: &EntryDraft) -> bool {
    let number = draft.get(EntryField::Number);
    number.is_some() && number == draft.get(EntryField::Replaces)
}

type ChoiceState = Entity<SelectState<SearchableVec<Choice>>>;

/// One field.
struct FormField {
    field: EntryField,
    /// Where the user types; without it they can only choose.
    input: Option<Entity<InputState>>,
    choices: Option<ChoiceState>,
}

/// The fields of one condition.
pub(super) struct Form {
    id: i64,
    fields: Vec<FormField>,
    _subscriptions: Vec<Subscription>,
}

/// True if the workbook has a fixed list of words.
fn is_fixed(field: EntryField) -> bool {
    matches!(
        field,
        EntryField::Interpolated
            | EntryField::Incremental
            | EntryField::Invoicing
            | EntryField::Kind
            | EntryField::Signed
            | EntryField::Source
    )
}

fn hint(field: EntryField, year: u16) -> SharedString {
    let text = match field {
        EntryField::Grants => "3%, 80,000, from 10%: 3%, from 20%: 4% or from 1,000,000: 5,000",
        EntryField::Due | EntryField::From | EntryField::Until => "Day.month.year",
        EntryField::ContractYear => "Four digits",
        EntryField::Validity => return format!("permanent or only {year}").into(),
        EntryField::Ticket | EntryField::Comment | EntryField::Replaces => "If there is one",
        _ => "",
    };
    text.into()
}

/// What can be chosen for a field.
fn choices(
    field: EntryField,
    entry: &SavedEntry,
    list: &EntryList,
    book: &EntryBook,
) -> Vec<Choice> {
    let draft = &entry.draft;
    let choice = |title: &str, value: &str| Choice {
        title: title.to_owned().into(),
        values: vec![(field, value.to_owned())],
    };
    let fixed = |words: &[&str]| words.iter().map(|word| choice(word, word)).collect();
    let supplier = draft.get(EntryField::Supplier).unwrap_or_default();
    // Those of all suppliers if this one has no row.
    let used = |supplier: &str| -> Vec<Choice> {
        let used = book.choices(supplier, [field]);
        let used = used.iter().filter(|[value]| !value.is_empty());
        used.map(|[value]| choice(value, value)).collect()
    };
    match field {
        EntryField::Interpolated | EntryField::Incremental | EntryField::Signed => {
            fixed(&["yes", "no"])
        }
        EntryField::Invoicing => fixed(&["quarterly", "bi-annually", "annually", "one-off"]),
        EntryField::Kind => fixed(&["Purchase Price Reduction", "Service"]),
        EntryField::Validity => {
            let only = format!("only {}", book.year());
            fixed(&["permanent", &only])
        }
        EntryField::Supplier => {
            let suppliers = book.all_suppliers().into_iter();
            suppliers.map(|name| choice(name, name)).collect()
        }
        EntryField::Source => {
            let mut sources = used("");
            sources.push(choice("None: the supplier's purchases", ""));
            sources
        }
        EntryField::Currency => used(supplier),
        EntryField::Organisation | EntryField::Contractor | EntryField::SapNumber => {
            let values = book.supplier_values(supplier, field);
            values.iter().map(|value| choice(value, value)).collect()
        }
        // A line belongs to where its figures come from.
        EntryField::Identifier => {
            let used = book.choices(supplier, [EntryField::Source, field]);
            let used = used.into_iter().filter(|[source, _]| !source.is_empty());
            used.map(|[source, line]| Choice {
                title: format!("{line} ({source})").into(),
                values: vec![(EntryField::Source, source), (field, line)],
            })
            .collect()
        }
        EntryField::Replaces => book
            .rows_of(supplier)
            .map(|row| {
                let id = row.get(EntryField::Number);
                choice(&format!("{id} · {}", row.get(EntryField::Description)), id)
            })
            .collect(),
        EntryField::Number => list
            .reusable(entry)
            .into_iter()
            .map(|row| {
                let id = row.id();
                let name = row.get(EntryField::Description);
                Choice {
                    title: format!("Keep {id} · {name}").into(),
                    values: vec![
                        (field, id.to_owned()),
                        (EntryField::Replaces, id.to_owned()),
                    ],
                }
            })
            .collect(),
        EntryField::Description
        | EntryField::Grants
        | EntryField::Due
        | EntryField::ContractYear
        | EntryField::From
        | EntryField::Until
        | EntryField::Ticket
        | EntryField::Comment => Vec::new(),
    }
}

impl Form {
    /// The fields of a condition of the list.
    pub(super) fn new(
        id: i64,
        list: &EntryList,
        window: &mut Window,
        cx: &mut Context<EntriesView>,
    ) -> Option<Self> {
        let entry = list.entry(id)?;
        let draft = &entry.draft;
        let book = list.book().ok()?;
        let mut fields = Vec::with_capacity(EntryField::ALL.len());
        let mut subscriptions = Vec::new();
        for field in EntryField::ALL {
            let text = draft.get(field);
            let input = (!is_fixed(field)).then(|| {
                let text = text.unwrap_or_default().to_owned();
                cx.new(|cx| {
                    InputState::new(window, cx)
                        .placeholder(hint(field, list.year()))
                        .default_value(text)
                })
            });
            if let Some(input) = &input {
                subscriptions.push(cx.subscribe_in(
                    input,
                    window,
                    move |this, input, event: &InputEvent, window, cx| {
                        if matches!(event, InputEvent::Change) {
                            let text = input.read(cx).value().trim().to_owned();
                            let text = Some(text.as_str()).filter(|text| !text.is_empty());
                            if field == EntryField::Number {
                                this.free_row(id, text, window, cx);
                            }
                            this.set(id, &[(field, text)], cx);
                        }
                    },
                ));
            }
            let choices = choices(field, entry, list, book);
            let choices = (!choices.is_empty()).then(|| {
                let own = text.map(|text| vec![(field, text.to_owned())]);
                let own = own.filter(|_| is_fixed(field));
                cx.new(|cx| {
                    let choices = SearchableVec::new(choices);
                    let mut state =
                        SelectState::new(choices, None, window, cx).searchable(!is_fixed(field));
                    if let Some(own) = own {
                        state.set_selected_value(&own, window, cx);
                    }
                    state
                })
            });
            if let Some(choices) = &choices {
                subscriptions.push(cx.subscribe_in(
                    choices,
                    window,
                    |this, _, event, window, cx| {
                        if let SelectEvent::Confirm(Some(values)) = event {
                            this.choose(values, window, cx);
                        }
                    },
                ));
            }
            fields.push(FormField {
                field,
                input,
                choices,
            });
        }
        Some(Self {
            id,
            fields,
            _subscriptions: subscriptions,
        })
    }

    pub(super) fn view(
        &self,
        entry: &SavedEntry,
        list: &EntryList,
        cx: &Context<EntriesView>,
    ) -> Div {
        let theme = cx.theme();
        let (muted, danger) = (theme.muted_foreground, theme.danger);
        let problems = list.check(entry).problems;
        let is_one_off = entry.draft.get(EntryField::Invoicing) == Some("one-off");
        let fields = self
            .fields
            .iter()
            .filter(|own| own.field != EntryField::Due || is_one_off)
            // The row that is overwritten is no other one.
            .filter(|own| own.field != EntryField::Replaces || !keeps_number(&entry.draft));
        let lines = fields.map(|own| {
            let field = own.field;
            let has_problem = problems.iter().any(|problem| {
                matches!(problem,
                    EntryProblem::Missing(at) | EntryProblem::Unreadable(at) if *at == field)
            });
            let input = own.input.as_ref().map(|input| {
                div()
                    .id(field.code())
                    .test_support()
                    .flex_1()
                    .min_w_0()
                    .child(Input::new(input).small())
            });
            let choices = own.choices.as_ref().map(|choices| {
                let choice = Select::new(choices)
                    .id(SharedString::from(format!("choose-{}", field.code())))
                    .small()
                    .menu_width(gpui_kit::px(320.))
                    .placeholder("Choose")
                    .search_placeholder("Search")
                    .accessibility_label(field.name());
                let place = div().child(choice);
                if own.input.is_some() {
                    place.w_24().flex_none()
                } else {
                    place.flex_1().min_w_0()
                }
            });
            let suggest = (field == EntryField::Number && list.no_numbers().is_none()).then(|| {
                Button::new("entries-suggest")
                    .small()
                    .label("Suggest")
                    .on_click(cx.listener(|this, _, window, cx| this.suggest(window, cx)))
            });
            let url = (field == EntryField::Ticket).then(|| {
                let key = entry.draft.get(field)?;
                list.book().ok()?.links().url(key)
            });
            let open = url.flatten();
            let open = open.map(|url| opens("entries-open-ticket", "Open".to_owned(), url));
            h_flex()
                .gap_2()
                .child(
                    div()
                        .w_32()
                        .flex_none()
                        .text_color(if has_problem { danger } else { muted })
                        .child(field.name()),
                )
                .children(input)
                .children(choices)
                .children(suggest)
                .children(open)
        });
        v_flex()
            .gap_1()
            .children(Self::spans(entry, cx))
            .children(lines)
    }

    /// Buttons for the time that a condition with an invoice date is for.
    fn spans(entry: &SavedEntry, cx: &Context<EntriesView>) -> Option<Div> {
        let draft = &entry.draft;
        let spans = Span::ALL.into_iter().enumerate();
        let buttons: Vec<Button> = spans
            .filter_map(|(index, span)| {
                let days = draft.days_of(span)?;
                let is_own = days
                    .iter()
                    .all(|(field, day)| draft.get(*field) == Some(day));
                Some(
                    Button::new(("entries-span", index))
                        .small()
                        .label(span.name())
                        .selected(is_own)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.choose(&days, window, cx);
                        })),
                )
            })
            .collect();
        let label = div()
            .w_32()
            .flex_none()
            .text_color(cx.theme().muted_foreground)
            .child("It is for");
        (!buttons.is_empty()).then(|| h_flex().gap_2().child(label).children(buttons))
    }
}

impl EntriesView {
    /// Takes over what the user chose from a list.
    pub(crate) fn choose(
        &mut self,
        values: &[(EntryField, String)],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(id) = self.form.as_ref().map(|form| form.id) else {
            return;
        };
        let mut values = values.to_vec();
        let list = self.list(cx);
        if let [(EntryField::Supplier, supplier)] = values.as_slice()
            && let (Some(entry), Ok(book)) = (list.entry(id), list.book())
        {
            // What all of its rows have in common is filled in too.
            let filled = book.empty_draft(supplier);
            let empty = filled
                .iter()
                .filter(|(field, _)| entry.draft.get(*field).is_none());
            values.extend(empty.map(|(field, text)| (field, text.to_owned())));
        }
        let mut fields: Vec<_> = values
            .iter()
            .map(|(field, text)| (*field, Some(text.as_str())))
            .collect();
        if values == [(EntryField::Source, String::new())] {
            fields.push((EntryField::Identifier, None));
        }
        self.set(id, &fields, cx);
        self.renew(window, cx);
    }

    /// Forgets the row that was overwritten once another number is typed.
    fn free_row(
        &mut self,
        id: i64,
        number: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let entry = self.list(cx).entry(id);
        let is_freed = entry.is_some_and(|entry| {
            keeps_number(&entry.draft) && entry.draft.get(EntryField::Number) != number
        });
        if !is_freed {
            return;
        }
        self.set(id, &[(EntryField::Replaces, None)], cx);
        let fields = self.form.iter().flat_map(|form| &form.fields);
        let mut fields = fields.filter(|own| own.field == EntryField::Replaces);
        if let Some(input) = fields.next().and_then(|own| own.input.clone()) {
            input.update(cx, |input, cx| input.set_value("", window, cx));
        }
    }

    /// Gives the condition shown the number of its name or a free one. If it
    /// keeps a number, it gets a free one.
    fn suggest(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let list = self.list(cx);
        let id = self.form.as_ref().map(|form| form.id);
        let Some(entry) = id.and_then(|id| list.entry(id)) else {
            return;
        };
        let id = entry.id;
        let mut draft = entry.draft.clone();
        let is_kept = keeps_number(&draft);
        draft.clear(EntryField::Number);
        if is_kept {
            draft.clear(EntryField::Replaces);
        } else {
            list.reuse_numbers(std::slice::from_mut(&mut draft));
        }
        list.fill_numbers(std::slice::from_mut(&mut draft), Some(id));
        let number = draft.get(EntryField::Number).map(str::to_owned);
        let replaces = draft.get(EntryField::Replaces).map(str::to_owned);
        let fields = [
            (EntryField::Number, number.as_deref()),
            (EntryField::Replaces, replaces.as_deref()),
        ];
        self.set(id, &fields, cx);
        self.renew(window, cx);
    }

    /// Shows the fields as they are saved.
    fn renew(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(item) = self.selected {
            self.select(item, window, cx);
        }
    }
}

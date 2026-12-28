//! The first screen: the query and the files.

use std::path::PathBuf;

use anyhow::{Context as _, Result};
use gpui_kit::{
    AppContext, ClipboardItem, Context, Div, EventEmitter, InteractiveElement, IntoElement,
    ParentElement, PathPromptOptions, Render, SharedString, StatefulInteractiveElement, Styled,
    Window,
    base::TestSupportExt,
    component::{
        ActiveTheme, Disableable,
        alert::Alert,
        button::{Button, ButtonVariants},
        h_flex, v_flex,
    },
    div,
    prelude::FluentBuilder,
    px,
};
use soda_core::{Quarter, for_year};
use soda_store::Store;
use tracing::{error, info};

// The test program cannot start itself as the app.
#[cfg(test)]
use crate::contracts::files::test_support::pages as read_pages;
#[cfg(not(test))]
use crate::contracts::process::read_pages;
use crate::{
    accruals::files::OpenedAccruals,
    app::SharedStore,
    contracts::files::{OpenedContracts, open_contracts},
    files::{self, CalculatedBook, Checked, Chosen, Loaded, Saved},
    invoices::{Invoices, read_postings},
    outputs::OutputList,
    text,
    tickets::files::{OpenedTickets, open_tickets},
};

/// The files were read; [`OpenScreen::take_ready`] has them.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Opened;

/// What was read from the files.
#[derive(Debug, Clone)]
pub(crate) enum Ready {
    /// Figures to review.
    Review(Box<Loaded>),
    /// A checked workbook.
    Check(Checked),
    /// A calculated workbook.
    Calculate(CalculatedBook),
    /// The file of a workbook and what goes to accounting from it.
    Outputs(PathBuf, Box<OutputList>),
    /// The file of a workbook and what its closing needs.
    Accruals(PathBuf, Box<OpenedAccruals>),
    /// A workbook's conditions and the contracts to compare them with.
    Contracts(Box<OpenedContracts>),
    /// The rows of a workbook with tickets.
    Tickets(Box<OpenedTickets>),
}

/// The ticket that contracts belong to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ContractTicket {
    pub(crate) key: String,
    /// True if its contracts are not signed yet.
    pub(crate) is_unsigned: bool,
}

/// What the user started.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Work {
    Review,
    Check,
    Calculate,
    Outputs,
    Accruals,
    Contracts,
    Tickets,
    Postings,
}

/// Which file is being chosen.
#[derive(Debug, Clone, Copy)]
enum Choice {
    Workbook,
    Result,
    Reports,
    Postings,
    Contracts,
}

/// The first screen.
pub(crate) struct OpenScreen {
    store: SharedStore,
    today: Quarter,
    /// The years the query can be copied for, the likelier one first.
    years: Vec<u16>,
    workbook: Option<PathBuf>,
    result: Option<PathBuf>,
    reports: Vec<PathBuf>,
    /// The file with the SAP postings that was loaded last, and its last day.
    postings: Option<(String, u32)>,
    working: Option<Work>,
    ready: Option<Ready>,
    /// The ticket that the contracts belong to.
    ticket: Option<ContractTicket>,
    /// What went wrong last.
    error: Option<SharedString>,
    /// What went well last.
    note: Option<SharedString>,
}

impl EventEmitter<Opened> for OpenScreen {}

impl OpenScreen {
    /// A screen with nothing chosen yet.
    pub(crate) fn new(store: SharedStore, today: Quarter, error: Option<SharedString>) -> Self {
        let year = today.year();
        // In the first quarter the last one of the year before is filled in.
        let years = if today.number() == 1 {
            vec![year - 1, year]
        } else {
            vec![year]
        };
        // A broken database shows its error once it is used.
        let postings = store.borrow().sap().ok().flatten();
        Self {
            postings: postings.map(|file| (file.name, file.postings.last_day)),
            store,
            today,
            years,
            workbook: None,
            result: None,
            reports: Vec::new(),
            working: None,
            ready: None,
            ticket: None,
            error,
            note: None,
        }
    }

    /// What was read, once.
    pub(crate) fn take_ready(&mut self) -> Option<Ready> {
        self.ready.take()
    }

    /// The ticket that the contracts belong to, once.
    pub(crate) fn take_ticket(&mut self) -> Option<ContractTicket> {
        self.ticket.take()
    }

    /// True while files are read.
    pub(crate) fn is_working(&self) -> bool {
        self.working.is_some()
    }

    /// Lets the user choose the contracts of a ticket.
    pub(crate) fn contracts_of(&mut self, ticket: ContractTicket, cx: &mut Context<Self>) {
        self.ticket = Some(ticket);
        Self::choose(Choice::Contracts, cx);
    }

    /// Shows how something went: a note, or the error.
    pub(crate) fn report(&mut self, result: Result<SharedString>, cx: &mut Context<Self>) {
        self.error = None;
        self.note = None;
        match result {
            Ok(note) => self.note = Some(note),
            Err(error) => {
                error!(error = format!("{error:#}"), "the open screen failed");
                self.error = Some(format!("{error:#}").into());
            }
        }
        cx.notify();
    }

    fn paste_query(&mut self, cx: &mut Context<Self>) {
        let text = cx.read_from_clipboard().and_then(|item| item.text());
        let result = text
            .context("The clipboard has no text. Copy the query first.")
            .and_then(|text| {
                for_year(&text, 2000).context(
                    "The text on the clipboard has no date such as '2026-01-01', so it is not the \
                     query.",
                )?;
                self.store.borrow().save_query(&text)
            })
            .map(|()| "The query is saved on this computer.".into());
        self.report(result, cx);
    }

    fn copy_query(&mut self, year: u16, cx: &mut Context<Self>) {
        let query = self.store.borrow().query();
        let result = query
            .and_then(|query| {
                query
                    .and_then(|query| for_year(&query, year))
                    .context("There is no saved query.")
            })
            .map(|query| {
                cx.write_to_clipboard(ClipboardItem::new_string(query));
                format!("The query for {year} is on the clipboard.").into()
            });
        self.report(result, cx);
    }

    fn choose(choice: Choice, cx: &mut Context<Self>) {
        let answer = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: matches!(choice, Choice::Reports | Choice::Contracts),
            prompt: None,
        });
        cx.spawn(async move |this, cx| {
            let chosen = match answer.await {
                Ok(Ok(paths)) => Ok(paths.unwrap_or_default()),
                Ok(Err(error)) => Err(error.context("the file window failed")),
                // The window was closed; nothing is left to report to.
                Err(_) => return,
            };
            this.update(cx, |this, cx| match chosen {
                // The user changed their mind.
                Ok(paths) if paths.is_empty() => {}
                Ok(paths) => {
                    this.error = None;
                    match choice {
                        Choice::Workbook => this.workbook = paths.into_iter().next(),
                        Choice::Result => this.result = paths.into_iter().next(),
                        // More of them can be in another folder.
                        Choice::Reports => {
                            this.reports.extend(paths);
                            this.reports.sort();
                            this.reports.dedup();
                        }
                        Choice::Contracts => this.contracts(paths, cx),
                        Choice::Postings => {
                            if let Some(path) = paths.into_iter().next() {
                                this.load_postings(path, cx);
                            }
                        }
                    }
                    cx.notify();
                }
                Err(error) => this.report(Err(error), cx),
            })
            .ok();
        })
        .detach();
    }

    /// Reads the postings in the background and keeps them in the database.
    fn load_postings(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.working = Some(Work::Postings);
        self.note = None;
        let read = cx.background_spawn(async move { read_postings(&path) });
        cx.spawn(async move |this, cx| {
            let read = read.await;
            this.update(cx, |this, cx| {
                this.working = None;
                let saved = read.and_then(|file| {
                    this.store.borrow_mut().save_sap(&file)?;
                    Ok(file)
                });
                let note = saved.map(|file| {
                    let last = file.postings.last_day;
                    info!(
                        invoiced = file.postings.invoiced.len(),
                        "loaded the postings"
                    );
                    this.postings = Some((file.name, last));
                    format!("The SAP postings up to {} are saved.", text::day(last)).into()
                });
                this.report(note, cx);
            })
            .ok();
        })
        .detach();
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        let Some(workbook) = self.workbook.clone() else {
            return;
        };
        let chosen = Chosen {
            workbook,
            result: self.result.clone(),
            reports: self.reports.clone(),
        };
        let saved = saved(&self.store.borrow());
        let saved = match saved {
            Ok(saved) => saved,
            Err(error) => return self.report(Err(error), cx),
        };
        self.start(Work::Review, cx, move || {
            files::load(&chosen, saved).map(|loaded| Ready::Review(Box::new(loaded)))
        });
    }

    fn check(&mut self, cx: &mut Context<Self>) {
        if let Some(workbook) = self.workbook.clone() {
            let sources = self.store.borrow().sources();
            let sources = match sources {
                Ok(sources) => sources,
                Err(error) => return self.report(Err(error), cx),
            };
            self.start(Work::Check, cx, move || {
                files::check(workbook, &sources).map(Ready::Check)
            });
        }
    }

    fn calculate(&mut self, cx: &mut Context<Self>) {
        if let Some(workbook) = self.workbook.clone() {
            self.start(Work::Calculate, cx, move || {
                files::calculate(workbook).map(Ready::Calculate)
            });
        }
    }

    fn outputs(&mut self, cx: &mut Context<Self>) {
        if let Some(workbook) = self.workbook.clone() {
            let today = self.today;
            // Without the files, amounts could be billed twice.
            let remembered = {
                let store = self.store.borrow();
                let read = || {
                    Ok((
                        store.outputs()?,
                        store.accepted()?,
                        store.recorded()?,
                        store.corrections()?,
                        Invoices::read(&store)?,
                    ))
                };
                read()
            };
            let (files, accepted, recorded, corrections, invoices) = match remembered {
                Ok(remembered) => remembered,
                Err(error) => return self.report(Err(error), cx),
            };
            self.start(Work::Outputs, cx, move || {
                let opened = files::outputs(&workbook, today)?;
                let list =
                    OutputList::new(opened, files, accepted, recorded, corrections, invoices);
                Ok(Ready::Outputs(workbook, Box::new(list)))
            });
        }
    }

    fn accruals(&mut self, cx: &mut Context<Self>) {
        let Some(workbook) = self.workbook.clone() else {
            return;
        };
        let today = self.today;
        self.start(Work::Accruals, cx, move || {
            let opened = files::accruals(&workbook, today)?;
            Ok(Ready::Accruals(workbook, Box::new(opened)))
        });
    }

    fn contracts(&mut self, contracts: Vec<PathBuf>, cx: &mut Context<Self>) {
        let Some(workbook) = self.workbook.clone() else {
            return;
        };
        self.start(Work::Contracts, cx, move || {
            let opened = open_contracts(&workbook, &contracts, read_pages)?;
            Ok(Ready::Contracts(Box::new(opened)))
        });
    }

    fn tickets(&mut self, cx: &mut Context<Self>) {
        if let Some(workbook) = self.workbook.clone() {
            self.start(Work::Tickets, cx, move || {
                open_tickets(&workbook).map(|opened| Ready::Tickets(Box::new(opened)))
            });
        }
    }

    /// True if other work than `work` is being done.
    fn is_busy_with_other(&self, work: Work) -> bool {
        self.working.is_some_and(|working| working != work)
    }

    /// Reads files in the background.
    fn start(
        &mut self,
        work: Work,
        cx: &mut Context<Self>,
        read: impl FnOnce() -> Result<Ready> + Send + 'static,
    ) {
        self.working = Some(work);
        self.error = None;
        self.note = None;
        cx.notify();
        let read = cx.background_spawn(async move { read() });
        cx.spawn(async move |this, cx| {
            let ready = read.await;
            this.update(cx, |this, cx| {
                this.working = None;
                match ready {
                    Ok(ready) => {
                        info!(?work, "read the files");
                        this.ready = Some(ready);
                        cx.emit(Opened);
                        cx.notify();
                    }
                    Err(error) => this.report(Err(error), cx),
                }
            })
            .ok();
        })
        .detach();
    }

    fn query_step(&self, cx: &mut Context<Self>) -> Div {
        // A broken database shows its error once it is used.
        let has_query = matches!(self.store.borrow().query(), Ok(Some(_)));
        let text = if has_query {
            "Copy it, run it and save the result as a CSV file."
        } else {
            "Copy your query to the clipboard once. The app keeps it on this computer and sets the \
             year for you."
        };
        let copy = self
            .years
            .iter()
            .filter(|_| has_query)
            .enumerate()
            .map(|(index, &year)| {
                Button::new(SharedString::from(format!("open-copy-{year}")))
                    .label(format!("Copy query for {year}"))
                    .when(index == 0, ButtonVariants::primary)
                    .on_click(cx.listener(move |this, _, _, cx| this.copy_query(year, cx)))
            })
            .collect::<Vec<_>>();
        let paste = Button::new("open-paste")
            .label(if has_query {
                "Replace with clipboard"
            } else {
                "Paste query from clipboard"
            })
            .on_click(cx.listener(|this, _, _, cx| this.paste_query(cx)));
        step(
            "1",
            "Query",
            text,
            h_flex().flex_wrap().gap_2().children(copy).child(paste),
            cx,
        )
    }

    fn file_step(&self, choice: Choice, cx: &mut Context<Self>) -> Div {
        let (number, title, text, id, paths) = match choice {
            Choice::Result => (
                "2",
                "Query result",
                "The CSV file with the result. Leave it out to fill reports only.",
                "open-result",
                self.result.as_slice(),
            ),
            Choice::Reports => (
                "3",
                "Supplier reports",
                "One or more Excel files from suppliers. Leave them out to fill autoshipments \
                 only.",
                "open-reports",
                self.reports.as_slice(),
            ),
            Choice::Postings => (
                "4",
                "SAP postings",
                "The file with the current SAP postings, for accruals and accounting. The app \
                 keeps it until you choose a newer one.",
                "open-postings",
                [].as_slice(),
            ),
            Choice::Workbook | Choice::Contracts => (
                "5",
                "Workbook copy",
                "A copy of the master file. It stays unchanged: filling writes a new copy, and \
                 checking and calculating only read it.",
                "open-workbook",
                self.workbook.as_slice(),
            ),
        };
        let loaded = matches!(choice, Choice::Postings);
        let names: Vec<String> = if loaded {
            let kept = self.postings.iter();
            kept.map(|(name, last)| format!("{name}, up to {}", text::day(*last)))
                .collect()
        } else {
            paths.iter().map(|path| files::file_name(path)).collect()
        };
        let color = if names.is_empty() {
            cx.theme().muted_foreground
        } else {
            cx.theme().foreground
        };
        let removable = !names.is_empty() && matches!(choice, Choice::Result | Choice::Reports);
        let label = if matches!(choice, Choice::Reports) {
            "Add files…"
        } else {
            "Choose file…"
        };
        let buttons = h_flex()
            .gap_3()
            .child(
                Button::new(id)
                    .label(label)
                    .when(loaded, |button| {
                        button
                            .loading(self.working == Some(Work::Postings))
                            .disabled(self.is_busy_with_other(Work::Postings))
                    })
                    .on_click(cx.listener(move |_, _, _, cx| Self::choose(choice, cx))),
            )
            .when(removable, |action| {
                action.child(
                    Button::new(SharedString::from(format!("{id}-remove")))
                        .ghost()
                        .label("Remove")
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if matches!(choice, Choice::Reports) {
                                this.reports.clear();
                            } else {
                                this.result = None;
                            }
                            cx.notify();
                        })),
                )
            });
        // Long names stay below the buttons.
        let action = v_flex().gap_1().child(buttons).child(
            v_flex()
                .text_color(color)
                .when(names.is_empty(), |list| list.child("No file chosen"))
                .children(names.into_iter().map(|name| div().truncate().child(name))),
        );
        step(number, title, text, action, cx)
    }
}

/// Everything the database remembers for the review.
fn saved(store: &Store) -> Result<Saved> {
    Ok(Saved {
        decisions: store.decisions()?,
        choices: store.supplier_choices()?,
    })
}

/// One numbered step.
fn step(
    number: &'static str,
    title: &'static str,
    text: &'static str,
    action: impl IntoElement,
    cx: &Context<OpenScreen>,
) -> Div {
    let theme = cx.theme();
    h_flex()
        .items_start()
        .gap_4()
        .p_3()
        .border_1()
        .border_color(theme.border)
        .rounded(theme.radius_lg)
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size_7()
                .rounded_full()
                .bg(theme.secondary)
                .text_color(theme.secondary_foreground)
                .child(number),
        )
        .child(
            v_flex()
                .flex_1()
                // Lets long texts wrap inside the frame.
                .min_w_0()
                .gap_1()
                .child(div().text_base().child(title))
                .child(div().text_color(theme.muted_foreground).child(text)),
        )
        .child(div().w(px(380.)).flex_none().child(action))
}

impl Render for OpenScreen {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let ready = self.workbook.is_some() && (self.result.is_some() || !self.reports.is_empty());
        let message = |id: &'static str, alert: Alert| div().id(id).test_support().child(alert);
        let review = Button::new("open-review")
            .primary()
            .label("Review figures")
            .disabled(!ready || self.is_busy_with_other(Work::Review))
            .loading(self.working == Some(Work::Review))
            .on_click(cx.listener(|this, _, _, cx| this.load(cx)));
        let check = Button::new("open-check")
            .label("Check workbook")
            .disabled(self.workbook.is_none() || self.is_busy_with_other(Work::Check))
            .loading(self.working == Some(Work::Check))
            .on_click(cx.listener(|this, _, _, cx| this.check(cx)));
        let calculate = Button::new("open-calculate")
            .label("Calculate")
            .disabled(self.workbook.is_none() || self.is_busy_with_other(Work::Calculate))
            .loading(self.working == Some(Work::Calculate))
            .on_click(cx.listener(|this, _, _, cx| this.calculate(cx)));
        let outputs = Button::new("open-outputs")
            .label("Files for accounting")
            .disabled(self.workbook.is_none() || self.is_busy_with_other(Work::Outputs))
            .loading(self.working == Some(Work::Outputs))
            .on_click(cx.listener(|this, _, _, cx| this.outputs(cx)));
        let accruals = Button::new("open-accruals")
            .label("Accruals")
            .disabled(self.workbook.is_none() || self.is_busy_with_other(Work::Accruals))
            .loading(self.working == Some(Work::Accruals))
            .on_click(cx.listener(|this, _, _, cx| this.accruals(cx)));
        let contracts = Button::new("open-contracts")
            .label("Contracts…")
            .disabled(self.workbook.is_none() || self.is_busy_with_other(Work::Contracts))
            .loading(self.working == Some(Work::Contracts))
            .on_click(cx.listener(|this, _, _, cx| {
                this.ticket = None;
                Self::choose(Choice::Contracts, cx);
            }));
        let tickets = Button::new("open-tickets")
            .label("Tickets")
            .disabled(self.workbook.is_none() || self.is_busy_with_other(Work::Tickets))
            .loading(self.working == Some(Work::Tickets))
            .on_click(cx.listener(|this, _, _, cx| this.tickets(cx)));
        let entries = Button::new("open-entries")
            .label("New conditions")
            .disabled(self.workbook.is_none() || self.working.is_some())
            .on_click(cx.listener(|this, _, _, cx| {
                this.ticket = None;
                this.contracts(Vec::new(), cx);
            }));
        // Scrolls once many reports are chosen.
        v_flex()
            .id("open")
            .size_full()
            .items_center()
            .overflow_y_scroll()
            .p_4()
            .child(
                v_flex()
                    .my_auto()
                    .w(px(940.))
                    .gap_3()
                    .child(div().text_2xl().child("Quarterly figures"))
                    .child(self.query_step(cx))
                    .child(self.file_step(Choice::Result, cx))
                    .child(self.file_step(Choice::Reports, cx))
                    .child(self.file_step(Choice::Postings, cx))
                    .child(self.file_step(Choice::Workbook, cx))
                    .children(
                        self.error.clone().map(|error| {
                            message("open-error", Alert::error("open-error-text", error))
                        }),
                    )
                    .children(
                        self.note.clone().map(|note| {
                            message("open-note", Alert::success("open-note-text", note))
                        }),
                    )
                    .child(
                        h_flex()
                            .justify_end()
                            .gap_2()
                            .child(check)
                            .child(tickets)
                            .child(contracts)
                            .child(entries)
                            .child(calculate)
                            .child(outputs)
                            .child(accruals)
                            .child(review),
                    ),
            )
    }
}

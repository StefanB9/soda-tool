//! The first screen: the query and the files.

mod buttons;
mod steps;

use std::path::PathBuf;

use anyhow::{Context as _, Result};
use gpui_kit::{
    AppContext, ClipboardItem, Context, EventEmitter, InteractiveElement, IntoElement,
    ParentElement, PathPromptOptions, Render, SharedString, StatefulInteractiveElement, Styled,
    Window,
    base::TestSupportExt,
    component::{
        Disableable,
        alert::Alert,
        button::{Button, ButtonVariants},
        h_flex, v_flex,
    },
    div, px,
};
use soda_core::{Quarter, Reporting, for_year};
use soda_excel::Results;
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
    reporting::open_reporting,
    text,
    tickets::files::{OpenedTickets, open_all_tickets},
};

/// The files were read; [`OpenScreen::take_ready`] has them.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Opened;

/// The user wants to see the backups of the database.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ShowBackups;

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
    /// The rows with tickets of one or two workbooks, the oldest first.
    Tickets(Vec<OpenedTickets>),
    /// The suppliers of a workbook that report.
    Reporting(Reporting),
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
    Reporting,
    Postings,
}

/// Which file is being chosen.
#[derive(Debug, Clone, Copy)]
enum Choice {
    Workbook,
    LastYear,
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
    /// The workbook of another year, for tickets and new conditions.
    last_year: Option<PathBuf>,
    result: Option<PathBuf>,
    reports: Vec<PathBuf>,
    /// The file with the SAP postings that was loaded last, and its last day.
    postings: Option<(String, u32)>,
    working: Option<Work>,
    ready: Option<Ready>,
    /// What the user should know about what was read.
    notice: Option<SharedString>,
    /// The ticket that the contracts belong to.
    ticket: Option<ContractTicket>,
    /// What the user should know all the time.
    warning: Option<SharedString>,
    /// What went wrong last.
    error: Option<SharedString>,
    /// What went well last.
    note: Option<SharedString>,
}

impl EventEmitter<Opened> for OpenScreen {}

impl EventEmitter<ShowBackups> for OpenScreen {}

impl OpenScreen {
    /// A screen with nothing chosen yet.
    pub(crate) fn new(store: SharedStore, today: Quarter, warning: Option<SharedString>) -> Self {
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
            last_year: None,
            result: None,
            reports: Vec::new(),
            working: None,
            ready: None,
            notice: None,
            ticket: None,
            warning,
            error: None,
            note: None,
        }
    }

    /// What was read, once.
    pub(crate) fn take_ready(&mut self) -> Option<Ready> {
        self.ready.take()
    }

    /// What the user should know about it, once.
    pub(crate) fn take_notice(&mut self) -> Option<SharedString> {
        self.notice.take()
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

    /// Shows something until the app is closed.
    pub(crate) fn warn(&mut self, text: SharedString, cx: &mut Context<Self>) {
        self.warning = Some(text);
        cx.notify();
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
                        Choice::LastYear => this.last_year = paths.into_iter().next(),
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

    /// The workbooks that tickets and new conditions need; none without the
    /// first one.
    fn workbooks(&self) -> Vec<PathBuf> {
        let first = self.workbook.iter();
        let books = first.chain(self.last_year.iter().filter(|_| self.workbook.is_some()));
        books.cloned().collect()
    }

    fn contracts(&mut self, contracts: Vec<PathBuf>, cx: &mut Context<Self>) {
        let workbooks = self.workbooks();
        if workbooks.is_empty() {
            return;
        }
        self.start(Work::Contracts, cx, move || {
            let opened = open_contracts(&workbooks, &contracts, read_pages)?;
            Ok(Ready::Contracts(Box::new(opened)))
        });
    }

    fn tickets(&mut self, cx: &mut Context<Self>) {
        let workbooks = self.workbooks();
        if !workbooks.is_empty() {
            self.start(Work::Tickets, cx, move || {
                open_all_tickets(&workbooks).map(Ready::Tickets)
            });
        }
    }

    fn reporting(&mut self, cx: &mut Context<Self>) {
        if let Some(workbook) = self.workbook.clone() {
            self.start(Work::Reporting, cx, move || {
                open_reporting(&workbook).map(Ready::Reporting)
            });
        }
    }

    /// True if other work than `work` is being done.
    fn is_busy_with_other(&self, work: Work) -> bool {
        self.working.is_some_and(|working| working != work)
    }

    /// The workbooks whose results a page shows.
    fn calculated_by_excel(&self, work: Work) -> Vec<PathBuf> {
        match work {
            Work::Check | Work::Calculate | Work::Outputs | Work::Accruals => {
                self.workbook.iter().cloned().collect()
            }
            Work::Tickets => self.workbooks(),
            Work::Review | Work::Contracts | Work::Reporting | Work::Postings => Vec::new(),
        }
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
        let books = self.calculated_by_excel(work);
        let read = cx.background_spawn(async move {
            let ready = read()?;
            anyhow::Ok((ready, files::results(&books)?))
        });
        cx.spawn(async move |this, cx| {
            let ready = read.await;
            this.update(cx, |this, cx| {
                this.working = None;
                match ready {
                    Ok((ready, results)) => {
                        info!(?work, ?results, "read the files");
                        this.notice = notice(results);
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
}

/// What to say about results that are not up to date. Only the tickets are
/// shown with old ones.
fn notice(results: Results) -> Option<SharedString> {
    let what = match results {
        Results::Current => return None,
        Results::Unfinished => {
            "Excel saved a workbook before it had finished calculating, so some results can be old."
        }
        Results::Stale => {
            "Excel has not calculated a workbook since the app filled it. Estimates and purchasers \
             can be old, so the file for your colleagues cannot be written."
        }
    };
    Some(format!("{what} {}", files::RECALCULATE).into())
}

/// Everything the database remembers for the review.
fn saved(store: &Store) -> Result<Saved> {
    Ok(Saved {
        decisions: store.decisions()?,
        choices: store.supplier_choices()?,
    })
}

impl Render for OpenScreen {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let message = |id: &'static str, alert: Alert| div().id(id).test_support().child(alert);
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
                    .child(
                        h_flex()
                            .justify_between()
                            .child(div().text_2xl().child("Quarterly figures"))
                            .child(
                                Button::new("open-backups")
                                    .ghost()
                                    .label("Backups…")
                                    .disabled(self.working.is_some())
                                    .on_click(cx.listener(|_, _, _, cx| cx.emit(ShowBackups))),
                            ),
                    )
                    .children(self.warning.clone().map(|warning| {
                        message("open-warning", Alert::warning("open-warning-text", warning))
                    }))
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
                    .child(self.buttons(cx)),
            )
    }
}

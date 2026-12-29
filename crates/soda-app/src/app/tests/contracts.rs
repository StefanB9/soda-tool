//! The contracts page in the window.

use super::*;
use crate::contracts::files::test_support::{CONTRACT, contract_book, pdf};

impl Harness<'_> {
    /// Opens contracts next to a workbook with these rows.
    fn contracts(&mut self, rows: &[[&str; 3]]) -> Result<()> {
        let book = contract_book(rows)?;
        self.contracts_in(&book)
    }

    /// Opens contracts next to a workbook.
    pub(super) fn contracts_in(&mut self, book: &[u8]) -> Result<()> {
        let book = self.dir.file("contracts.xlsx", book)?;
        let contract = self.dir.file("acme.pdf", &pdf(CONTRACT)?)?;
        let broken = self.dir.file("broken.pdf", b"no PDF")?;
        self.contract_files(book, vec![contract, broken])
    }

    /// Opens files next to a workbook.
    pub(super) fn contract_files(&mut self, book: PathBuf, files: Vec<PathBuf>) -> Result<()> {
        self.choose("open-workbook", book)?;
        self.click("open-contracts")?;
        self.cx.simulate_path_prompt_response(|_| Some(files));
        self.cx.run_until_parked();
        Ok(())
    }

    pub(super) fn select_contract_line(&mut self, place: usize) -> Result<()> {
        let page = self.cx.update(|cx| match &self.soda.read(cx).screen {
            Screen::Contracts(page, _) => Ok(page.clone()),
            _ => bail!("not on the contracts page"),
        })?;
        self.cx.update_window(self.window, |_, window, cx| {
            page.update(cx, |page, cx| {
                let item = page.at(place, cx).context("no such line")?;
                page.select(item, window, cx);
                anyhow::Ok(())
            })
        })??;
        self.cx.run_until_parked();
        Ok(())
    }
}

fn contracts_remember_what_the_user_decided(cx: &mut TestAppContext) -> Result<()> {
    let rows = [
        ["W-1", "Marketing", "0.09"],
        ["W-2", "Marketing", "0.09"],
        ["W-3", "Data", "0.03"],
    ];
    let mut app = Harness::new("contracts", cx)?;
    app.contracts(&rows)?;
    app.click("contracts-confirm")?;
    assert!(!app.shows("contracts-confirm")?, "the supplier is known");
    app.select_contract_line(0)?;
    assert!(app.shows("contracts-words")?);
    assert!(!app.shows("contracts-again")?, "the app has just looked");
    assert!(!app.shows("contracts-accept")?, "a row has to be chosen");
    app.click(("contracts-choose", 0_usize))?;
    assert!(!app.shows(("contracts-choose", 0_usize))?);
    assert!(app.shows("contracts-again")?, "the user chose");
    app.click(("contracts-tab", 2_usize))?;
    app.select_contract_line(0)?;
    assert!(!app.shows("contracts-accept")?, "it is the same");
    // The promotion has no row, and the data has another share.
    app.click(("contracts-tab", 0_usize))?;
    for note in ["not yet entered", "agreed by mail"] {
        app.select_contract_line(0)?;
        app.click("contracts-note")?;
        app.type_text(note)?;
        app.click("contracts-accept")?;
    }
    assert!(app.shows("contracts-empty")?, "everything is decided");
    app.click("contracts-back")?;
    app.contracts(&rows)?;
    assert!(!app.shows("contracts-confirm")?, "still known");
    assert!(app.shows("contracts-empty")?, "still decided");
    app.click("contracts-back")?;
    let mut changed = rows;
    changed[2][2] = "0.04";
    app.contracts(&changed)?;
    app.select_contract_line(0)?;
    assert!(app.shows("contracts-accept")?, "the share changed");
    app.click(("contracts-tab", 1_usize))?;
    app.select_contract_line(0)?;
    app.click("contracts-undo")?;
    assert!(app.shows("contracts-empty")?, "taken back");
    Ok(())
}

fn contracts_say_what_cannot_be_read(cx: &mut TestAppContext) -> Result<()> {
    let mut app = Harness::new("unread-contracts", cx)?;
    app.contracts(&[["W-1", "Marketing", "0.09"]])?;
    assert!(!app.shows("contracts-problem")?);
    app.click(("contracts-tab", 4_usize))?;
    assert!(!app.shows("contracts-empty")?, "the growth bonus");
    app.select_contract_line(0)?;
    app.click(("contracts-file", 1_usize))?;
    assert!(app.shows("contracts-problem")?);
    assert!(!app.shows("contracts-empty")?, "no list looks finished");
    app.click(("contracts-file", 0_usize))?;
    assert!(!app.shows("contracts-problem")?);
    Ok(())
}

#[gpui_kit::test]
fn test_contracts_remember_what_the_user_decided(cx: &mut TestAppContext) {
    check(&contracts_remember_what_the_user_decided(cx));
}

#[gpui_kit::test]
fn test_contracts_say_what_cannot_be_read(cx: &mut TestAppContext) {
    check(&contracts_say_what_cannot_be_read(cx));
}

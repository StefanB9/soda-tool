//! Reads PDFs in a process of its own: a damaged file can end the process
//! that reads it, or keep it busy forever.

use std::{
    env,
    fmt::Write as _,
    fs,
    io::{Read, Write as _, stdout},
    path::Path,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, anyhow, bail, ensure};
use soda_core::{ContractCell, ContractLine, ContractPage};
use soda_pdf::Page;

/// The argument that makes the app read a PDF instead of opening its window.
pub(crate) const READ_PDF: &str = "--read-pdf";
/// A contract takes about a second.
const LIMIT: Duration = Duration::from_secs(30);
/// How often to look whether the process has finished.
const STEP: Duration = Duration::from_millis(10);

/// Prints the text of a PDF for the process that asked for it.
pub(crate) fn print_pages(path: &Path) -> Result<()> {
    let bytes = fs::read(path).context("cannot read the file")?;
    let text = write_pages(&soda_pdf::read(&bytes)?)?;
    stdout()
        .write_all(text.as_bytes())
        .context("nobody waits for the text")
}

/// Reads a PDF in another process.
pub(crate) fn read_pages(path: &Path) -> Result<Vec<ContractPage>> {
    // A file that cannot be opened has nothing to do with its contents.
    fs::File::open(path).context("cannot open the file")?;
    let program = env::current_exe().context("the app cannot find itself")?;
    let mut command = Command::new(program);
    command.arg(READ_PDF).arg(path);
    parse_pages(&run(command, LIMIT)?)
}

/// What a program prints, if it ends well and in time.
fn run(mut command: Command, limit: Duration) -> Result<String> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .context("cannot start reading the PDF")?;
    let mut output = child.stdout.take().context("the PDF's text is lost")?;
    // The process waits for someone to take its text.
    let reading = thread::spawn(move || {
        let mut text = String::new();
        output.read_to_string(&mut text).map(|_| text)
    });
    let start = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().context("reading the PDF failed")? {
            break status;
        }
        if start.elapsed() >= limit {
            child.kill().context("reading the PDF does not stop")?;
            child.wait().context("reading the PDF does not stop")?;
            bail!("reading the PDF took too long");
        }
        thread::sleep(STEP);
    };
    ensure!(
        status.success(),
        "the PDF is damaged, protected or of an unusual kind"
    );
    let text = reading
        .join()
        .map_err(|_| anyhow!("the PDF's text is lost"))?;
    text.context("the PDF's text is lost")
}

/// One line for each part, with tabs between its values.
fn write_pages(pages: &[Page]) -> Result<String> {
    let mut text = String::new();
    for page in pages {
        text.push_str("page\n");
        for line in &page.lines {
            writeln!(text, "line\t{}", line.top)?;
            for cell in &line.cells {
                let own = cell.text.replace(char::is_control, " ");
                writeln!(text, "cell\t{}\t{}\t{own}", cell.left, cell.right)?;
            }
        }
    }
    text.push_str("end\n");
    Ok(text)
}

fn parse_pages(text: &str) -> Result<Vec<ContractPage>> {
    let text = text
        .strip_suffix("end\n")
        .context("the PDF's text is cut off")?;
    let mut pages: Vec<ContractPage> = Vec::new();
    for part in text.lines() {
        let mut values = part.splitn(4, '\t');
        let kind = values.next();
        let mut number = || values.next()?.parse::<f64>().ok();
        let added = match kind {
            Some("page") => {
                pages.push(ContractPage::default());
                Some(())
            }
            Some("line") => number().and_then(|top| {
                let cells = Vec::new();
                pages.last_mut()?.lines.push(ContractLine { top, cells });
                Some(())
            }),
            Some("cell") => number().zip(number()).and_then(|(left, right)| {
                let text = values.next()?.to_owned();
                let line = pages.last_mut()?.lines.last_mut()?;
                line.cells.push(ContractCell { left, right, text });
                Some(())
            }),
            _ => None,
        };
        added.context("the PDF's text is mixed up")?;
    }
    Ok(pages)
}

#[cfg(test)]
mod tests {
    use soda_pdf::{Cell, Line};

    use super::*;

    /// This test program, as it prints its tests.
    fn itself() -> Result<Command> {
        let mut command = Command::new(env::current_exe()?);
        command.arg("--list");
        Ok(command)
    }

    #[test]
    fn test_pages_survive_the_way_between_processes() -> Result<()> {
        let page = Page {
            lines: vec![Line {
                top: 12.25,
                cells: vec![Cell {
                    left: 1.5,
                    right: 20.125,
                    text: "Höhe\t\u{FFFD}\n5%".to_owned(),
                }],
            }],
        };
        let read = parse_pages(&write_pages(&[page, Page::default()])?)?;
        let cell = ContractCell {
            left: 1.5,
            right: 20.125,
            text: "Höhe \u{FFFD} 5%".to_owned(),
        };
        let line = ContractLine {
            top: 12.25,
            cells: vec![cell],
        };
        assert_eq!(
            read,
            [ContractPage { lines: vec![line] }, ContractPage::default()]
        );
        for text in [
            "",
            "page\n",
            "cell\t1\t2\tx\nend\n",
            "page\nline\tx\nend\n",
            "other\nend\n",
        ] {
            assert!(parse_pages(text).is_err(), "{text}");
        }
        Ok(())
    }

    #[test]
    fn test_run_gives_the_text_or_says_what_went_wrong() -> Result<()> {
        assert!(run(itself()?, LIMIT)?.contains("test_run_gives_the_text"));
        let error = |command, limit| run(command, limit).err().map(|error| error.to_string());
        let late = error(itself()?, Duration::ZERO);
        assert_eq!(late.as_deref(), Some("reading the PDF took too long"));
        let mut wrong = itself()?;
        wrong.arg("--no-such-option");
        let failed = error(wrong, LIMIT);
        assert_eq!(
            failed.as_deref(),
            Some("the PDF is damaged, protected or of an unusual kind")
        );
        Ok(())
    }

    #[test]
    fn test_read_pages_names_a_missing_file() {
        let error = read_pages(Path::new("no such file.pdf")).err();
        let text = error.map(|error| error.to_string());
        assert_eq!(text.as_deref(), Some("cannot open the file"));
    }
}

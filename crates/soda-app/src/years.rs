//! Reads the workbooks of two years.

use std::{path::PathBuf, thread};

use anyhow::{Result, anyhow, ensure};
use gpui_kit::component::{Selectable, Sizable, button::Button};

use crate::files::file_name;

/// Reads workbooks at the same time. Several of them need different years.
pub(crate) fn read_years<T: Send>(
    paths: &[PathBuf],
    read: impl Fn(&PathBuf) -> Result<T> + Sync,
    year: impl Fn(&T) -> u16,
) -> Result<Vec<T>> {
    let books = thread::scope(|scope| -> Result<Vec<T>> {
        let threads: Vec<_> = paths
            .iter()
            .map(|path| scope.spawn(|| read(path)))
            .collect();
        let failed = |_| anyhow!("reading a workbook failed unexpectedly");
        threads
            .into_iter()
            .map(|thread| thread.join().map_err(failed)?)
            .collect()
    })?;
    if let ([first, second], [first_path, second_path]) = (books.as_slice(), paths) {
        for (book, path) in [(first, first_path), (second, second_path)] {
            ensure!(
                year(book) > 0,
                "the year of {} cannot be read from its headers",
                file_name(path)
            );
        }
        ensure!(
            year(first) != year(second),
            "{} and {} are both for {}. Choose the workbooks of two years, or remove one of them.",
            file_name(first_path),
            file_name(second_path),
            year(first)
        );
    }
    Ok(books)
}

/// A button that shows the workbook of a year.
pub(crate) fn year_button(id: &'static str, year: u16, is_shown: bool) -> Button {
    Button::new((id, usize::from(year)))
        .small()
        .label(format!("SODA {year}"))
        .selected(is_shown)
}

/// The answers to the question for which of two years something is: their
/// names and years.
pub(crate) fn year_answers(years: [u16; 2]) -> [(String, Vec<u16>); 3] {
    let [first, second] = years;
    [
        (first.to_string(), vec![first]),
        (second.to_string(), vec![second]),
        ("Both".to_owned(), years.to_vec()),
    ]
}

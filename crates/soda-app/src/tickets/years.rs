//! What a ticket needs in the workbooks of several years.

use soda_core::{TicketStep, Todo};

use super::step_text;

/// "2025 and 2026".
fn joined(years: &[u16]) -> String {
    let years: Vec<String> = years.iter().map(ToString::to_string).collect();
    years.join(" and ")
}

/// The steps that are left in a few words, each with its years: "2025: To be
/// checked, 2026: Enter as signed". If nothing is left it says why.
pub(crate) fn steps_text(steps: &[TicketStep]) -> String {
    let is_open = |step: &&TicketStep| !matches!(step.todo, Todo::Done(_));
    let mut groups: Vec<(Todo, Vec<u16>)> = Vec::with_capacity(steps.len());
    for step in steps.iter().filter(is_open) {
        match groups.iter_mut().find(|(todo, _)| *todo == step.todo) {
            Some((_, years)) => years.extend(step.year),
            None => groups.push((step.todo, step.year.into_iter().collect())),
        }
    }
    if groups.is_empty() {
        let first = steps.first().map(|step| step_text(step.todo));
        return first.unwrap_or_default().to_owned();
    }
    let texts = groups.iter().map(|(todo, years)| match (todo, years) {
        (Todo::OpenWorkbook, years) if !years.is_empty() => {
            format!("Open SODA {} to go on", joined(years))
        }
        (todo, years) if years.is_empty() => step_text(*todo).to_owned(),
        (todo, years) => format!("{}: {}", joined(years), step_text(*todo)),
    });
    texts.collect::<Vec<_>>().join(", ")
}

#[cfg(test)]
mod tests {
    use soda_core::Finished;

    use super::*;

    #[test]
    fn test_steps_text_names_the_years_that_are_open() {
        let text = |steps: &[(u16, Todo)]| {
            let steps: Vec<_> = steps
                .iter()
                .map(|(year, todo)| TicketStep {
                    year: Some(*year).filter(|year| *year > 0),
                    todo: *todo,
                })
                .collect();
            steps_text(&steps)
        };
        let done = Todo::Done(Finished::Checked);
        let enter = Todo::EnterSigned;
        assert_eq!(text(&[(0, Todo::Check)]), "To be checked");
        assert_eq!(text(&[(2025, done), (2026, done)]), "Checked");
        assert_eq!(
            text(&[(2026, enter), (2025, done)]),
            "2026: Enter as signed"
        );
        assert_eq!(
            text(&[(2025, enter), (2026, enter)]),
            "2025 and 2026: Enter as signed"
        );
        assert_eq!(
            text(&[(2026, Todo::Check), (2025, Todo::OpenWorkbook)]),
            "2026: To be checked, Open SODA 2025 to go on"
        );
        assert_eq!(text(&[]), "");
    }
}

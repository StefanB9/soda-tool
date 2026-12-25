//! Reading a PDF in a process of its own, with the real program.

#[path = "support/pdf.rs"]
mod support;

use std::{
    env, fs, process,
    process::{Command, Output},
};

use anyhow::{Context, Result};

/// What the program prints for a file with these contents.
fn read(name: &str, contents: &[u8]) -> Result<Output> {
    let path = env::temp_dir().join(format!("soda-{name}-{}.pdf", process::id()));
    fs::write(&path, contents)?;
    let output = Command::new(env!("CARGO_BIN_EXE_soda"))
        .arg("--read-pdf")
        .arg(&path)
        .output();
    fs::remove_file(&path).context("cannot remove the test file")?;
    Ok(output?)
}

#[test]
fn test_program_prints_the_cells_of_a_pdf() -> Result<()> {
    let output = read(
        "good",
        &support::pdf("0 | 32 Bonus | 100 1.5%\n20 | 32 Term")?,
    )?;
    assert!(output.status.success());
    let expected = [
        "page",
        "line\t0",
        "cell\t32\t54.5\tBonus",
        "cell\t100\t118\t1.5%",
        "line\t20",
        "cell\t32\t50\tTerm",
        "end",
    ];
    let text = String::from_utf8(output.stdout)?;
    assert_eq!(text.lines().collect::<Vec<_>>(), expected);
    Ok(())
}

#[test]
fn test_program_fails_on_a_damaged_pdf() -> Result<()> {
    let mut pdf = support::pdf("0 | 32 Bonus")?;
    pdf.truncate(40);
    let output = read("damaged", &pdf)?;
    assert!(!output.status.success());
    assert_eq!(String::from_utf8(output.stdout)?, "");
    Ok(())
}

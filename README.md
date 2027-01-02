# Baking SODA (soda-tool)

A Windows desktop app that helps with off-invoice supplier conditions: bonuses, marketing
contributions and other discounts that are settled after the invoice. It works next to an existing
Excel master workbook and does not replace it.

**Status:** all planned stages are built. The files it writes still have to be confirmed in Excel.

## What it does

| Step | Result |
|---|---|
| Review figures | Puts autoshipment and supplier report figures into a new copy of the workbook |
| Check workbook | Finds errors, missing matches, unusual entries and changes since the last copy |
| Calculate | Calculates each condition separately and compares it with Excel |
| Files for accounting | Writes the SAP upload sheet, the price reduction file and the service file |
| Accruals | Works out what is not invoiced yet, under IFRS and HGB |
| Contracts | Compares signed PDF contracts with the workbook's conditions |
| New conditions | Prepares new rows and lists the cells to change, as a small Excel file |
| Drafts | Enters contracts that are not signed yet, and lists what changes once they are |

## Principles

- **The master is safe.** The app reads copies and only writes new files. It never overwrites a
  file it was given.
- **Excel counts.** The app double-checks Excel's results; it does not correct them silently.
- **Nothing is guessed.** What cannot be matched or calculated is shown, and the user decides.
- **Everything stays local.** Files, contracts and decisions are processed on the computer. No
  figure is sent anywhere.

## Using it

1. Refresh the queries in the workbook, save it, and make a copy.
2. Start `Baking SODA.exe`. It needs no installation.
3. Choose the files on the first page. Only the workbook copy is always needed; SAP postings are
   needed for reliable accruals and for free condition numbers.
   Last year's workbook is optional: tickets and new conditions then cover both years.
4. Click the step you need. The app says what it needs from you.
5. Open written files in Excel and check them before they go anywhere.

The app is made for one particular workbook layout: it finds sheets and columns by their names. The
layout is described in the [plans](docs/plan/00-roadmap.md).

Decisions and the log are kept in `%LOCALAPPDATA%\soda` (`soda.db` and `soda.log`, with
the logs of the nine starts before). The app
backs up `soda.db` every day into `backups` next to it and, if you choose one, into a second folder:
it holds confirmed matches, reasons and the condition numbers given out.

## Building it

You need Windows, [rustup](https://rustup.rs) and the Visual Studio C++ build tools. The nightly
toolchain is installed from `rust-toolchain.toml`. Tests run with
[nextest](https://nexte.st).

```bash
cargo run --release -p soda-app    # Start the app
cargo xtask package                # Build the app for other Windows computers
cargo xtask check                  # Format, lints, type check and all tests
cargo xtask clean                  # Delete the app's database on this computer; its backups stay
```

`cargo xtask package` writes
`target/portable/x86_64-pc-windows-msvc/release/Baking SODA.exe`. A normal
release build is tuned for the computer it is built on and may not start on another one.

## Structure

| Crate | Contents |
|---|---|
| `soda-app` | The window ("Baking SODA") |
| `soda-core` | The rules, without any file access |
| `soda-excel` | Reads workbooks, changes cells in a copy, writes new ones |
| `soda-pdf` | Reads the text of a PDF with its positions |
| `soda-store` | Keeps the user's decisions in SQLite |
| `xtask` | Developer tasks |

## Contributing

[CLAUDE.md](CLAUDE.md) has the engineering standards. In short: write the failing test first, plan
each stage in `docs/plan/`, and send changes to `dev` as a pull request.

This repository is public. Tests, documents and commits use invented data only: no real suppliers,
amounts, rates or condition numbers.

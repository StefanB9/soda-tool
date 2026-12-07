# M3: Desktop GUI shell

Approved 2026-12-07. Part of the [roadmap](00-roadmap.md).

The tool gets its window: a GPUI desktop app over the M2 store, with screens for imports and
batches, base series, reference data and manual entries. The CLI keeps working; both call one
service layer. From here on every milestone ships its screens with its logic.

## Decisions

| Topic | Decision |
|---|---|
| Toolkit | **GPUI** (Zed's GPU UI framework) with **gpui-component** for widgets. Chosen for speed, keyboard use and looks; build time does not count. No spike. |
| Source | crates.io only: `gpui-component` 0.12 and the `gpui-pre` snapshot of Zed's GPUI it pins (0.3.15, zed@a36d485). Both are upgraded together through the normal `cargo upgrade` workflow. If Zed's standalone crates.io release appears, moving to it is a separate `chore/` branch. |
| Layering | New library **`soda-app`**: the operations both front ends need (read a workbook, preview and record an import, base report, manual entries), returning typed results. The `soda` CLI formats them as text; the new **`soda-gui`** binary shows them. |
| Async | GPUI runs its own executor; the store needs tokio. A **backend thread** owns a current-thread tokio runtime (timers on) and the store; screens send requests and await replies on a oneshot channel inside `cx.spawn`. Screens see the backend only through a trait. |
| Language | English labels. |
| Formats | English: `1,412,300.00`, dates `2026-12-31`, months `2026-12`, as in the CLI. Amount inputs accept the same. |
| Layout | **Sidebar + tabs.** The sidebar lists the areas; opening a batch, base or supplier adds a tab; several stay open. `Ctrl+K` command palette jumps anywhere. Open tabs are restored on the next start. |
| Theme | Light and dark, following Windows at start-up, switchable in the title bar. |
| Database | The CLI's: `--db`, `SODA_DB`, else `%APPDATA%\soda\soda.db`. CLI and GUI may share one file (SQLite locking). |
| Tests | `soda-app` and the backend bridge: `#[tokio::test]` + `timeout`, as CLAUDE.md requires. Screens: plain unit tests of their state, plus **`#[gpui::test]`** interaction tests per screen (GPUI's deterministic executor, simulated input) against a fake backend. CLAUDE.md records this exception. |

## Crates and dependencies

```
core ← import, store ← app ← soda (CLI), soda-gui
```

- **`soda-app`** (library): depends on core, import, store. Holds what is now in the CLI's
  `convert.rs` and the logic of `commands/` (sheet choice, problem lists, unmapped main
  suppliers), as functions returning data. No text formatting, no file system: workbooks come
  in as bytes, so the CLI and the GUI's file picker both feed it.
- **`soda`** (CLI): parses arguments, reads files, calls `soda-app`, prints. Its output does not
  change; its tests stay as the regression check for the move.
- **`soda-gui`** (binary): window, screens, backend thread. `#![windows_subsystem = "windows"]`
  so no console opens. Tracing goes to `%APPDATA%\soda\logs\soda-gui.log`.

New dependencies (all `default-features = false`, minimum features):

| Crate | Why | Alternatives |
|---|---|---|
| `gpui-component` 0.12 (`gpui-pre` feature) | Table with virtual scrolling, forms, inputs, date picker, select, tabs, sidebar, command palette, dialogs, notifications, theming. | Zed's own `ui` crate is GPL; writing widgets ourselves is months of work. |
| `gpui` (package `gpui-pre`) 0.3 | Application, windows, entities, actions, native file dialog (`prompt_for_paths`), `TestAppContext`. Same version as gpui-component's. | — |
| `tokio` `sync` feature | Oneshot and mpsc channels between screens and the backend thread; their receivers work on any executor. | `futures` channels: one more crate for the same thing. |

## Store additions (`soda-store`)

- `batch_rows(batch)`: the stored rows of one batch, for the batch tab's table.
- `replaced_by(source, scope, months)`: the batches whose months an import would replace, so the
  preview can say so before anything is written.
- `setting(key)` / `set_setting(key, value)` on a new `setting` table: the open tabs and the
  theme, stored as plain text lines. No serde.

## Services (`soda-app`)

| Operation | Returns |
|---|---|
| `sheets(bytes)` | Visible sheets; the one to pre-select if there is only one. |
| `preview(bytes, sheet, source, options)` | Parsed rows **or** the row problems; months covered; batches that would lose months; unmapped main suppliers (sales). Nothing stored. |
| `record(preview)` | The batch receipt. |
| `base(scope, measure, period, currency, source)` | The base report, as today. |
| contractors, mapping, rates, figures, adjustments | List and enter, wrapping the store. |

Every operation keeps the M2 rule: an import with any unreadable row stores nothing.

## Screens (`soda-gui`)

Each screen is a state type (plain Rust, unit-tested) and a view over it.

1. **Shell.** Title bar (theme switch, database path), sidebar (Import, Batches, Bases,
   Contractors, Mapping, Rates, Figures & adjustments), tab strip, status bar for running jobs
   and errors, `Ctrl+K` palette, `Ctrl+W` closes a tab, `Ctrl+Tab` cycles.
2. **Import.** Choose a file (native dialog or drag and drop), source, sheet (pre-selected when
   only one is visible), and for article imports supplier, contractor and date range. Preview:
   row count, months, replaced batches, unmapped main suppliers, or the problem rows in a table
   (row, column, problem). **Import** records it and opens the batch.
3. **Batches.** All batches: id, source, scope, file, sheet, rows, months, imported by and when,
   replaced months. A batch tab shows its rows in a virtual table (sortable, filterable).
4. **Bases.** Supplier, contractor, period (date pickers), measure, currency, source; vendor /
   country / product-group filters. Monthly buckets, total, and left-out rows grouped by reason
   with counts, each group expandable to its rows.
5. **Contractors.** Company code → contractor and purchasing org: list, add, change.
6. **Mapping.** Main supplier → supplier and owner: list, filter; import a mapping sheet.
7. **Rates.** Month × currency grid, final and provisional marked. Read-only (rates are
   imported).
8. **Figures & adjustments.** Per supplier: figures and adjustments, enter new ones, supersede
   with a note; history shows superseded entries, who entered them and when.

## Tests

- `soda-app`: unit tests per operation; the existing CLI tests and the end-to-end test keep
  passing unchanged after the move; proptest (1000 cases) for preview vs record (recording a
  preview yields exactly the previewed months and replacements).
- Backend bridge: `#[tokio::test]` + `timeout`: requests are answered in order, a dropped
  screen does not stop the thread, store errors come back as errors.
- Screens: state unit tests (form validation, amount parsing and formatting with proptest
  round-trips, filters, sorting); one or more `#[gpui::test]` per screen that opens it, types
  and clicks, and checks what is shown, against a fake backend.
- Manual check on the real workbooks (local only): import, batch table with all purchase rows,
  a base with left-out rows.

## Order of work

1. `soda-app`: move the CLI's logic over, CLI on top, no behaviour change.
2. Store additions and the preview / record split.
3. `soda-gui` shell: window, theme, sidebar, tabs, palette, backend thread, settings.
4. Screens in the order above.
5. Tab restore, docs (README, CLAUDE.md structure and test exception).

## Out of scope

Agreement screens (M4) and later milestones' screens; editing or deleting imported data and
rates; German labels; screen-reader support (not in the released GPUI yet); installer and
updates (`cargo build --release` for now); several windows.

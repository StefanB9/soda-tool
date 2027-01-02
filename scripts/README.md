# Scripts

Helpers that need Windows itself and cannot be a `cargo xtask` task. Nothing that is needed again
belongs in `target/`: `cargo clean` empties it.

- `window/helpers.ps1`: finds buttons, rows and file windows of the app and takes screenshots. It
  uses messages, not the mouse, and a database of its own.
- `window/columns.ps1`: chooses columns of a contract and lists a changed kind.
- `window/drafts.ps1`: enters a draft contract and signs drafts.
- `window/keep-number.ps1`: enters a condition that keeps the number of a row with another name.
- `window/replaced.ps1`: makes signed rows improbable, signs drafts and lists dropped rows.
- `window/supplement.ps1`: enters two supplementary agreements with the same title.
- `window/annex.ps1`: enters conditions of an agreement with an annex and of several in
  one file, and goes back to the contract.
- `window/two-years.ps1`: compares a contract with the workbooks of two years and shows tickets
  with rows in either of them.
- `window/protect-data.ps1`: restores a damaged database and opens workbooks with old results.
- `window/reliable-closings.ps1`: shows a closing with two cut-off days, and what the app says after
  it was interrupted and after a crash.

```powershell
powershell -ExecutionPolicy Bypass -File scripts\window\drafts.ps1 -Exe <soda.exe> -Out <folder> `
    -Book <workbook> -Sap <postings> -Contract <pdf> -Same <draft number> -New <draft number>
```

Paths, numbers and names are always arguments, because this repository is public. The output folder
belongs outside the repository.

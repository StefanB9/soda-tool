# Stage 11: name, icon and the first free block of numbers

Approved on 2026-12-29. It solves the issues 10 and 11 of the [open issues](../open-issues.md).

## Numbers

- A supplier with conditions gets free numbers close to its own, as before.
- A supplier without any gets the first free block that is large enough for all conditions entered
  together. The same holds for letters the supplier has no number with.
- Conditions already listed in the app count as the supplier's own, so entering them one by one
  keeps them together.
- A number is free if neither the workbook copy, the SAP postings nor the app has it. Last year's
  workbook is not known.

## Name

- The app is called "Baking SODA": in the window's title, in Windows and as "Baking SODA.exe".
- The program inside the project stays `soda`, because cargo's programs have no spaces;
  `cargo xtask package` makes the copy with the new name.
- Database and log stay in `%LOCALAPPDATA%\soda`, so nothing has to be moved.

## Icon

- `crates/soda-app/assets/icon.ico` has 16 to 256 pixels. Up to 32 pixels it is made from
  `icon-small.svg`, whose box is larger, and above from `icon.svg`.
- `embed-resource` puts it into the exe. The window library already builds with it, so nothing new
  is downloaded. Alternatives such as `winresource` would be a second crate for the same thing.

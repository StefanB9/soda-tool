# Open issues

Found while using the app. The first four are planned in
[stage 9](plan/09-open-issues.md). Ideas and faults that nobody has worked on yet are under
[Improvements](#improvements). This file is public, so it has no real suppliers, condition numbers or
amounts.

| # | Area | Issue | Status |
|---|---|---|---|
| 1 | Check, Autoshipment, accruals | 0 in `Manual Entries` is treated like an empty cell | Built |
| 2 | Check | A reason can only be given per finding, not per condition | Built |
| 3 | Supplier reports | New: track which reports have arrived and which are missing | Built |
| 4 | New conditions | New: cover the tracking of conditions that come in by Jira ticket | Built |
| 5 | Tickets | No option for a contract that is not a condition agreement or has nothing to enter | Built |
| 6 | Tickets, contracts, new rows, written files | A ticket's key cannot be clicked to open the ticket | Built |
| 7 | Tickets | Tickets can belong to last year's workbook, but the page only knows one workbook | Built |
| 8 | Contracts, new rows | A contract with a new supplier cannot be entered from the contracts page | Built |
| 9 | Contracts | Files with several pages: a second table with conditions is not read, and nobody is told | Built |
| 10 | New rows | The suggested number is the next one, not the first free block | Built |
| 11 | App | The program has no icon and no name of its own | Built |
| 12 | Contracts, new rows | An existing number is not suggested although it can stay | Built |
| 13 | Contracts | New: read supplementary agreements | Built |

## 1. 0 is not the same as empty in `Manual Entries`

**Found:** 2026-12-28, with autoshipment rows.

**Meaning in the workbook**

- `0`: checked, there were no sales.
- Empty: not checked yet.

**What happens:** a condition whose autoshipment figures are 0 is listed in the check as having no
figures.

**Expected:** a figure of 0 counts as done and is not reported. An empty cell is still reported.

**Where it comes from** (from reading the code, not yet reproduced in a test)

- **Check:** the rule only looks at the condition's base. That is 0 in both cases, so the rule
  cannot tell them apart. It has to look at the quarters in `Manual Entries`
  (`soda-core/src/check/rules.rs`, `without_figures`).
- **Accruals:** probably the same mistake. Empty cells are read as 0, so a quarter entered as 0 can
  be estimated as a missing report (`calculate/volumes.rs`, `accrual/missing.rs`).
- **Autoshipment:** a supplier that is not in the query is shown as missing and never filled
  with 0. That was decided in `docs/plan/02a-autoshipment.md`.

**Decided (2026-12-28):** when a supplier is not in the query, the app offers a 0 that the user
ticks. Nothing is filled in without the tick. This replaces the rule in the autoshipment plan.

## 2. A reason is needed per condition

**Found:** 2026-12-28, on the check page.

**What happens:** a finding can cover many conditions, but it has one reason field and is accepted
as a whole. Example: all conditions without figures form a single finding, across all suppliers.

**Expected:** each condition of a finding can have its own reason.

**Where it comes from** (from reading the code)

- An accepted finding is stored with one reason and the list of its conditions
  (`soda-core/src/check.rs`, `Acceptance`; `soda-app/src/findings.rs`, `acceptance`).
- If one more condition joins later, the whole finding returns, including the conditions that were
  already explained. With a reason per condition, only the new one would be open.
- Reasons that are already saved have to be kept.
- Some findings are not about conditions, such as differing source files. They keep one reason.

**Decided (2026-12-28):** the user ticks one or more conditions and enters one reason for them. It
is saved for each condition separately, so a single one can be changed later.

## 3. Supplier report tracking (new feature)

**Requested:** 2026-12-28.

**Wanted:** the app shows which supplier reports are missing, requested, arrived and entered.

**What exists today** (from the plans and the database tables)

- The app fills figures from the reports it can read (`docs/plan/02b-supplier-reports.md`). It
  remembers how a report is assigned, but not that one arrived or for which quarter.
- The accruals list suppliers without purchases in the latest quarters
  (`docs/plan/05d-missing-purchases.md`). That is only seen at the closing.

**Related:** issue 1. An empty cell can mean that the report is still missing; 0 means checked.

**Decided (2026-12-28):** the app suggests who has to send a report: suppliers with active
conditions whose figures come from a supplier report. The user confirms the list once, can add or
remove suppliers, and sets how often each one reports (monthly, quarterly or yearly).

**Decided (2026-12-28):** each supplier and period has one of four steps, with its date: missing,
requested, arrived, entered in the workbook. A note can be added, such as a reminder or that there
were no purchases.

**Decided (2026-12-28):** the app sets the steps where it can, and the user can always change them.

- **Requested:** ticked by the user.
- **Arrived:** set when a report the app can read is opened; ticked by the user for all others.
- **Entered:** suggested when an opened workbook copy has figures for that supplier and period. 0
  counts as entered, an empty cell does not. This needs issue 1 first.

**Built (2026-12-28):**

- Arrived is only set for reports whose supplier the user confirmed on the page with the figures.
- A period counts as missing once it is over.
- Entered is suggested once every report row of the supplier has a figure for the quarter. A yearly
  report needs all four quarters. The workbook has no months, so the user ticks monthly reports.

## 4. Tracking of condition tickets (new feature)

**Requested:** 2026-12-28.

**Today:** new conditions come in by Jira ticket and are entered from there. A separate tracking
file is kept for this by hand.

**Wanted:** the tool covers that tracking.

**What the tracking file does** (read 2026-12-28)

- One sheet per quarter with one line per ticket. Tickets that are still open are carried over to
  the next quarter.
- Key, summary, type, status, supplier and entry step come from an export of the ticket system.
  The file looks them up with formulas.
- The purchaser and the value come from the workbook by formula, through a sheet with three of its
  columns.
- A new quarter starts as a copy of the last sheet, so old entries stay until it is cleared.
- By hand: signed, relevant, date, comment. Two colleagues then check the entries, each with a date
  and a finding. Findings get a response.
- Counters show how many of the relevant tickets were checked.

**What exists today:** the app reads and fills the workbook's ticket column. It has no list of
tickets and no status per ticket.

**What the tool can take over**

- Read the export directly, so no connection to the ticket system is needed.
- Link tickets and workbook rows: rows entered, value, purchaser, draft or signed. No extra sheet.
- Carry open tickets over and list what is still to do: relevant without a row, entered but not
  checked, finding without a response, signed while the row is still a draft.

**Decided (2026-12-28):** the user works in the app. It writes the quarter's overview as an Excel
file in today's layout; the colleagues keep checking there, and the app reads their dates and
findings back.

**Seen in the real files:** almost without exception, tickets with an approved contract have draft
rows, and tickets in post-processing or closed have signed rows. So the status could tell what to do.

**Decided (2026-12-28):** the ticket's status says what to do.

- **Contract approved:** enter as draft.
- **Post-processing:** enter as signed, or switch the draft with "Now signed".
- **Closed:** either signed or cancelled. The export does not say which, so the app asks when there
  is no signed row yet. Signed: as above. Cancelled: the draft's row is listed for deletion.
- **Any earlier status:** nothing to do yet.
- **Done:** the rows are signed, both colleagues have checked them and no finding is open; or the
  ticket is cancelled and has no row left; or the user marked it as not relevant.

**Changed while building (2026-12-28):** the two colleagues share the tickets, so one check is
enough. In the tracking file no ticket has both.

**Also needed:** listing a cancelled draft's row for deletion. Today the app only deletes a draft's
row when a signed row takes over its terms.

## 5. Tickets whose contract has nothing for the workbook

**Found:** 2026-12-28, on the page with the tickets.

**What happens:** such a ticket is listed under "To enter". The only fitting button is "Not
relevant", which stands apart from the other actions and keeps no reason.

**Expected:** the user can say

- that the contract is not a condition agreement, or
- that the contract has nothing to enter.

**Seen in the tracking file:** these tickets are "no" under relevant, or only have a comment. None
of the tickets with "no" was checked by a colleague.

**Decided (2026-12-28):** the user's answer finishes the ticket; no colleague has to check it.

**Built (2026-12-28):**

- Two buttons, "Not a condition agreement" and "Nothing to enter", replace "Relevant" and "Not
  relevant". They are also on the page with the contract when it was opened from a ticket.
- The colleagues' file of the quarter has "no" under relevant, the day of the decision and the
  reason in the comment.
- If the ticket has rows all the same, it is listed under "Findings" until the user takes the
  answer back or the rows are gone.
- Tickets that were already "no" stay done, without a reason.

## 6. A ticket's key does not open the ticket

**Found:** 2026-12-29, on the tickets page.

**Expected:** wherever a ticket's key is shown, a click opens the ticket, as in the workbook.

**Built**

- The address is not in the code or in a setting: the app takes it from the `HYPERLINK` formulas in
  the workbook's ticket column. The lowest link counts. A workbook without links shows plain texts.
- In the app: the list and panel of the tickets page, checks that differ, the contracts page, the
  form of a new row, and changes of the ticket's cell.
- In written files: the colleagues' file, and in the file with the new conditions the sheets "New
  rows" and "Changes". New rows are now pasted with "Formulas" instead of "Values", because "Values"
  would turn the link into a text.

## 7. Tickets that belong to last year's workbook

**Found:** 2026-12-29, on the tickets page.

**Today:** each year has its own master workbook. The tickets page looks for a ticket's rows only in
the one workbook that is open.

**What happens** (from reading the code, not yet reproduced in a test)

- A ticket whose rows are in last year's workbook looks as if it had none. Depending on its status,
  it is listed as still to enter, or the app asks whether it was signed or cancelled.
- Opening last year's workbook instead turns this around: this year's tickets then look as if they
  had no rows. The app also remembers which tickets had rows in the last workbook opened, so
  switching between the two can set a wrong day of entry.

**Expected:** the page handles tickets of both years, and a ticket with rows in last year's workbook
is not listed as missing.

**Decided (2026-12-29):** conditions are still entered into last year's workbook. So the app not only
looks up rows there, it also prepares new rows and "Now signed" for it. It has to know which
workbook a ticket belongs to and must not mix the two in the written files.

**Decided (2026-12-29):** the app suggests the year and the user can change it. Rows in one of the two
workbooks decide first, then the start date of the contract once it was opened. If neither is known,
the app asks.

**Decided (2026-12-29):** one ticket can need rows in both workbooks, for example when a contract starts
last year and extends automatically. The app tracks both years separately, and the ticket is only
done once both are. So the suggestion must look at the contract's extension too, not only at its
start date.

**Known (2026-12-29):** last year's workbook has the same columns; only the year numbers differ. The
contract reader already says whether a contract is extended every year.

**Built (2027-01-01)**

- The step for the workbook takes last year's copy as a second file. Contracts, tickets and new rows
  use both; everything else keeps using the first one.
- Each year has its own next step, its own list of new rows and its own file. A finished ticket is
  not reopened by the other workbook.
- A contract is entered for both years with one click: the same number, and the period of each year.
- A new number is free in both workbooks. If the other one has the number for another supplier, that
  year gets a number of its own.
- With only one workbook, the app names the one that is missing if it saw rows there before.

## 8. New suppliers

**Found:** 2026-12-29, while entering the conditions of a supplier that is not in the workbook yet.

**What happens:** the page asks to choose the supplier to compare the contract with its rows, but
the list has no fitting entry and there is no option for a new supplier.

**Expected:** the user can say that the supplier is new and give its name. All conditions of the
contract are then listed as new and can be entered, prefilled from the contract.

**Where it comes from** (from reading the code, not yet reproduced in a test)

- The list only offers suppliers that have rows in the workbook (`soda-app/src/contracts.rs`,
  `suppliers`).
- Without a supplier nothing is compared, so no condition is shown and none can be entered from the
  contract (`soda-app/src/contracts_page.rs`; `contracts_page/enter.rs`, `drafts`).
- "Empty row" on the page with the new conditions takes any supplier name, but fills in nothing from
  the contract.
- A new supplier has no rows to copy from: organisation, contractor, SAP number, currency and the
  row for its figures have to come from the contract or the user.

**Built (2026-12-29),** as planned in [stage 10](plan/10-new-suppliers.md):

- The list also has the suppliers that the workbook knows without conditions. Organisation,
  contractor and SAP number are filled in if there is only one value.
- "New supplier…" takes any other name. A name the workbook has in another spelling is not used
  twice, and similar names are shown.
- If several names fit the contract, none is suggested and the user chooses.

## 9. Contracts with several pages

**Found:** 2026-12-29, after a question about contracts where only one page has the conditions.

**What happened**

- Only the first table with conditions was read. A second one was left out without a word.
- A file whose first page is a picture was refused, even if the conditions could be read.
- An agreement named on an earlier page could be taken for the supplier's contract.

**Built (2026-12-29)**

- Every table with conditions is listed on its own, such as "file.pdf (1 of 2)". One that does not
  use the template is listed as one that cannot be read.
- Pages that are empty or only pictures are named under "To read". A scanned page with conditions
  still has to be entered by hand.
- The supplier's name comes from the page with the conditions, and only without one there from an
  earlier page.

## 10. The suggested number is not from the first free block

**Found:** 2026-12-29, while entering the conditions of a new supplier.

**What happens** (`soda-core/src/entry/numbers.rs`, `suggest`)

- A supplier without rows gets the number after the highest one that is used, although there are free
  blocks further down.
- A supplier with rows gets the free numbers closest to its own.

**Expected:** the first free block that is large enough for all conditions entered together.

**Decided (2026-12-29):** only for suppliers without rows. Suppliers with rows keep getting the free
numbers closest to their own.

**Known:** low numbers can be free only because last year's workbook used them; the app does not know
that workbook.

**Built (2026-12-29),** as planned in [stage 11](plan/11-name-icon-numbers.md). A new supplier's
later conditions stay close to those already listed for it.

## 11. An icon and a name

**Found:** 2026-12-29.

**What happens:** the program has the standard icon in the taskbar and is only called "soda".

**Expected:** an icon of its own and a good name.

**Built (2026-12-29):** the app is called "Baking SODA" and has an orange icon with a box and an "S".

## 12. Existing numbers are not reused

**Found:** 2026-12-29, while entering real conditions.

**Expected:** a condition keeps an existing number of the supplier if

- the name is exactly the same, or
- nothing was invoiced for that number yet, even if the name is different.

**What happens** (from reading the code)

- If the contract names a product range and the terms changed, a row with exactly the same name is
  only listed as a possible one (`soda-core/src/contract/matching.rs`, `fit`). The app does not say
  that its number stays, and "Enter it as a new row" gives a new one.
- For a different name the app recommends a new number. It never looks at whether the old one was
  invoiced (`soda-app/src/contracts_page/enter.rs`, `row_steps`). It only warns if it was.
- A signed draft can take over a signed row with the same or a similar name, but not one with a
  different name that was never invoiced.

**Decided (2026-12-29):** "nothing invoiced" is about the workbook's year only. The old row is
overwritten, so every number stays in one row.

**Built (2026-12-29),** as planned in [stage 12](plan/12-reuse-numbers.md).

## 13. Supplementary agreements

**Found:** 2026-12-29, with four signed examples.

**What happens:** the app refuses them, because the table "Conditions I" is missing.

**What they look like**

- One page with one condition: title, description, service or price reduction marked with "x",
  invoice date, net amount and comments. They have a number of their own and add to a contract that
  stays valid.
- Several of them can have the same title and only differ in the invoice date.
- An invoice date can be a day that does not exist, such as the 31st of a month with 30 days.

**Expected:** each one is read as a one-off condition and can be compared and entered like those of a
contract. The supplier's other rows are not reported as missing in the contract.

**To consider**

- With the same title, the rule for exactly the same name (issue 12) would overwrite the row of the
  agreement before. The name needs something that tells them apart.

**Decided:** the quarter is added to the name only if the invoice date clearly shows it and the title
is used more than once. The same description in several rows is fine. Built as described in
[plan 13](plan/13-supplementary-agreements.md).

## Improvements

Collected 2027-01-01 from the code, the plans and tests with local files. "Confirmed" means
seen in the code or in the files; "Built" is done, see [stage 18](plan/18-protect-data.md)
and [stage 19](plan/19-reliable-closings.md); everything else is an idea.

### Fix first

| # | Area | Improvement | Basis |
|---|---|---|---|
| 14 | All pages with figures | A filled copy that Excel has not recalculated still has old results. It is marked "recalculate on opening", but the app never looks for the mark. Block or warn | Built |
| 15 | Database | The app never copies `soda.db`. Copy it daily and before each format change, with a way to restore | Built |
| 16 | Database | If the database does not open, the app goes on with a temporary one and everything entered is lost on closing. Block saving | Built |
| 17 | Accruals | Postings are added up without their posting date, so a closing repeated later gives other accruals. Add a "postings up to" date, and a warning if the file ends before the closing month | Built |
| 18 | New rows | A new row counts as done once its number is in the workbook. Compare every cell with what the app wrote | Built |
| 19 | Calculation | Shared levels and maximums have no year and would apply to every workbook. Save them per year and offer to copy them | Built |
| 20 | App | A crash closes the window without a message, and the next start overwrites the log. Show a message and keep the last few logs | Built |

### Smaller faults

| # | Area | Improvement | Basis |
|---|---|---|---|
| 21 | App | The date is set at the start and in UTC, so it is wrong after a night left open | Confirmed |
| 22 | Contracts | "Not signed" and the chosen columns are saved by file name only, so another file with the same name inherits them | Confirmed |
| 23 | App | Two open windows do not see each other's changes and could suggest the same number | Confirmed |
| 24 | CSV files | Windows-1252 characters such as "€" or "–" are read wrongly | Confirmed |

### New checks

| # | Area | Improvement | Basis |
|---|---|---|---|
| 25 | Check | Signed conditions that still have a temporary number | Confirmed |
| 26 | Check | Signed conditions without a ticket | Confirmed |
| 27 | Tickets | The ticket's status does not fit the workbook, such as finished but not signed | Idea |
| 28 | Contracts | List the suppliers whose contract was never compared with the workbook | Idea |
| 29 | Check | The same terms twice under different numbers | Idea |
| 30 | Check | Pivot tables whose source ends before the last condition | Confirmed |
| 31 | Check | Change of year: compare the new workbook with the old one for missing permanent conditions, expired rows and old years in bases and queries | Idea |

### More value from the data

| # | Area | Improvement | Basis |
|---|---|---|---|
| 32 | Calculation | List the conditions that are close to their next bonus level, with the value of reaching it | Idea |
| 33 | Calculation | Compare each supplier's estimate with the result per quarter | Idea |
| 34 | Suppliers | One page per supplier: conditions, levels, invoiced and open amounts | Idea |
| 35 | Accruals | Explain the change since the last closing: new, invoiced, other volume, other terms | Idea |
| 36 | Accruals | Keep last year's conditions that are not invoiced yet in view | Idea |
| 37 | Contracts | This year's terms next to last year's, with the value of each change | Idea |

### Less manual work

| # | Area | Improvement | Basis |
|---|---|---|---|
| 38 | Files | Remember the last files and offer the newest copy in the folder | Idea |
| 39 | Files | Drag files onto the window | Idea |
| 40 | App | A checklist for the quarter's closing with the status of each step | Idea |
| 41 | Report tracking, contracts | Draft texts for missing reports and questions, to copy into an email | Idea |
| 42 | Tickets | Several files per ticket, with a warning if one is missing | Idea |
| 43 | Supplier reports | Readers for more suppliers, once their reports arrive | Idea |
| 44 | All lists | Export any list to Excel, including accepted findings with their reasons | Idea |

### Window

| # | Area | Improvement | Basis |
|---|---|---|---|
| 45 | Tables | Sort by column; it is switched off everywhere | Confirmed |
| 46 | App | Go from page to page without returning to the files page | Confirmed |
| 47 | App | One search for conditions, suppliers and tickets | Idea |
| 48 | App | Keyboard: arrows, Enter, Ctrl+F | Confirmed |
| 49 | App | Remember the window's size, tab and search | Confirmed |
| 50 | App | History per condition: what was decided, when and why | Idea |
| 51 | App | A help text on each page | Idea |

### Technical

| # | Area | Improvement | Basis |
|---|---|---|---|
| 52 | Tooling | One command that runs all steps on the local files and compares the results with saved ones | Idea |
| 53 | App | Show the version and the build date | Confirmed |
| 54 | Package | Sign the program, so that Windows does not warn about it | Idea |
| 55 | Tooling | Pin the Rust nightly version | Confirmed |
| 56 | Tooling | Test coverage cannot be measured with the current build settings | Confirmed |
| 57 | Store | Split `schema.rs` | Confirmed |
| 58 | README | Tickets and report tracking are missing from the table | Confirmed |
| 59 | Git | Promote `dev` to `main` once the manual tests pass | Confirmed |

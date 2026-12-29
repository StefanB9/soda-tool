# New suppliers

Approved 2026-12-29. Covers issue 8 of the [open issues](../open-issues.md): the conditions of a
supplier without any row can be entered from its contract.

## Where the suppliers come from

Only from the workbook that is open. No other file is loaded.

| Sheet | Gives |
|---|---|
| `Combined - Details` | suppliers with conditions, as today |
| `SAT File` | purchasing organisation and contractor |
| `Quarter Estimation` | purchasing organisation, contractor and SAP number |

A workbook without the last two sheets works as before.

## Contracts page

- The list also has the suppliers without conditions, marked "no conditions yet". They can be
  suggested by the contract's name too.
- **New supplier…** is for a supplier the workbook does not know. The name in the contract is
  filled in and can be changed. If the name exists in another spelling, that spelling is used.
  Similar names are shown as a warning.
- All conditions of such a contract are new and are entered as usual.

## New rows

- Organisation, contractor and SAP number are filled in if there is only one value. If there are
  several, the user chooses. If there is none, the field stays empty and is listed as missing.
- SAP numbers of other suppliers are no longer offered.
- The currency comes from the contract. The user chooses where the figures come from.
- A supplier with rows is filled in from its rows only, as today.

## Parts

1. `soda-core`: read the two sheets, suggest, compare names, fill in.
2. `soda-app`: the list, **New supplier…** and the form of a new row.
3. Proof: the suppliers of the real workbook, read in memory.

## Not included

Tickets for last year's workbook (issue 7), a separate supplier list as a file.

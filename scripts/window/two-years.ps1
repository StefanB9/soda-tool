# Clicks through a contract and the tickets next to the workbooks of two years,
# with screenshots. $Export is the ticket system's export, $Tracking the
# tracking file, $Ticket the number of a ticket with rows in last year's
# workbook only, $Supplier the contract's supplier, if the app does not know it,
# $Condition a condition without a row, which is entered for both years.
param(
    [Parameter(Mandatory)] $Exe, [Parameter(Mandatory)] $Out, [Parameter(Mandatory)] $Book,
    [Parameter(Mandatory)] $Last, [Parameter(Mandatory)] $Sap, [Parameter(Mandatory)] $Contract,
    [Parameter(Mandatory)] $Export, [Parameter(Mandatory)] $Tracking,
    [Parameter(Mandatory)] $Ticket, $Supplier, $Condition
)
. "$PSScriptRoot\helpers.ps1"
try {
    Start-Soda $Exe $Out
    Click "^Choose file" 1; Pick $Sap; Wait-Name "postings up to"
    Click "^Choose file" 2; Pick $Book
    Click "^Last year"; Pick $Last; Shot 0-files
    Click "^Contracts"; Pick $Contract; Wait-Name "^SODA \d{4}$"; Shot 1-contract
    if ($Supplier) { Choose $Supplier } else { Click "^Yes, this supplier" }
    Shot 2-newer-year
    Click "^SODA \d{4}$" 0; Shot 3-older-year
    Click "^Both$"; Click "^New rows"; Click "^Empty row"; Shot 4-new-row
    Click "Back to the contract"; Click "^SODA \d{4}$" 1
    if ($Condition) {
        Click "^To check"; Row $Condition; Click "^Enter it as a new row"; Shot 5a-newer-row
        Click "^SODA \d{4}$" 0; Click "^New rows"; Row $Condition; Shot 5b-older-row
    }
    Click "Files$"
    Click "^Tickets"; Wait-Name "^Load export"
    Click "^Load export"; Pick $Export; Wait-Name "^Read \d+ ticket"
    Click "^Take over"; Pick $Tracking; Wait-Name "^Took over"; Shot 6-to-enter
    Row "-\d"; Shot 7-asks-for-the-year
    Click "^Both$"; Shot 8-both-years
    Click "^Empty row"; Shot 9-new-rows
    Click "^To be checked"; Row "-$Ticket"; Shot 10-older-year-only
    Click "^Waiting"; Row " and \d{4}:"; Shot 11-rows-in-both
    Click "Files$"; Click "^Remove$"
    Click "^Tickets"; Click "^Waiting"; Row "Open SODA"; Shot 12-one-workbook
} finally { Stop-Soda }

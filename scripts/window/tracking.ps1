# Clicks through the pages for tickets and for suppliers' reports, with
# screenshots. $Export is the ticket system's export, $Tracking the tracking file.
param(
    [Parameter(Mandatory)] $Exe, [Parameter(Mandatory)] $Out,
    [Parameter(Mandatory)] $Book, [Parameter(Mandatory)] $Export, [Parameter(Mandatory)] $Tracking,
    $Contract
)
. "$PSScriptRoot\helpers.ps1"
try {
    Start-Soda $Exe $Out
    Click "^Choose file" 2; Pick $Book; Shot 0-files
    Click "^Tickets"; Wait-Name "^Load export"; Shot 1-empty
    Click "^Load export"; Pick $Export; Wait-Name "^Read \d+ ticket"
    Click "^Take over"; Pick $Tracking; Wait-Name "^Took over"; Shot 2-to-enter
    Row "-\d"; Shot 3-ticket
    Click "^Closed"; Row "-\d"; Shot 4-closed
    Click "^Not a condition agreement"; Click "^To enter"; Row "-\d"; Click "^Nothing to enter"
    Click "^Done"; Row "-\d"; Shot 4b-nothing-to-enter
    Click "^There is something to enter"
    if ($Contract) {
        Click "^To enter"; Row "-\d"; Click "^Enter from its contract"; Pick $Contract
        Wait-Name "^Not signed yet"; Shot 4c-contract; Click "^Nothing to enter"; Shot 4d-decided
        Click "Files$"; Click "^Tickets"
    }
    Click "^To be checked"; Row "-\d"; Shot 5-check
    Click "^Waiting"; Row "-\d"; Shot 6-waiting
    Click "^To enter"; Row "-\d"; Click "^Empty row"; Shot 7-new-row
    Click "^To be checked"
    Click "^File for colleagues"; Pick $Out 1152; Wait-Name "^Written"; Shot 8-written
    Click "Files$"
    Click "^Report tracking"; Wait-Name "report quarterly$"; Shot 9-suppliers
    Click "report quarterly$"; Row "Quarterly"; Shot 10-confirmed
    Click "^Missing"; Row "Q\d \d{4}"; Shot 11-missing
    Click "^Requested$"; Click "^Requested  "; Row "Q\d \d{4}"; Shot 12-requested
    Click "^Entered  "; Row "Q\d \d{4}"; Shot 13-entered
} finally { Stop-Soda }

# Restores a database that is damaged and opens workbooks with old results, with
# screenshots. $Filled is a copy that Excel has not calculated since the app
# filled it, $Unfinished one that Excel saved too early.
param(
    [Parameter(Mandatory)] $Exe, [Parameter(Mandatory)] $Out,
    [Parameter(Mandatory)] $Filled, [Parameter(Mandatory)] $Unfinished
)
. "$PSScriptRoot\helpers.ps1"
try {
    Start-Soda $Exe $Out
    Click "^Choose file" 2; Pick $Filled
    Click "^Check workbook"; Wait-Name "has not calculated"; Shot 1-refused
    Click "^Tickets"; Wait-Name "^Load export"; Shot 2-tickets; Click "Files$"
    Click "^Choose file" 2; Pick $Unfinished
    Click "^Calculate"; Wait-Name "Files$"; Shot 3-unfinished; Click "Files$"
    Click "^Backups"; Shot 4-backups
    Click "^Restore" 0; Shot 5-question; Click "^Restore it"; Shot 6-restored
    Stop-Soda; $script:soda.WaitForExit()
    Set-Content "$Out\appdata\soda\soda.db" "this is no database, but it has a few words in it"
    Start-Soda $Exe $Out
    Shot 7-damaged
    Click "^Restore" 0; Click "^Restore it"; Shot 8-restored
} finally { Stop-Soda }

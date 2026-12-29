# Clicks through a contract whose condition keeps the number of a row with
# another name, with screenshots. $Condition is the contract's name of the condition.
param(
    [Parameter(Mandatory)] $Exe, [Parameter(Mandatory)] $Out, [Parameter(Mandatory)] $Book,
    [Parameter(Mandatory)] $Sap, [Parameter(Mandatory)] $Contract, [Parameter(Mandatory)] $Condition
)
. "$PSScriptRoot\helpers.ps1"
try {
    Start-Soda $Exe $Out
    Click "^Choose file" 1; Pick $Sap; Wait-Name "^The SAP postings"
    Click "^Choose|^Change" 2; Pick $Book
    Click "^Contracts"; Pick $Contract
    Click "^Yes, this supplier"
    Row $Condition; Shot 1-condition
    Click "^New condition, keep"; Shot 2-new-row
    Click "^Suggest"; Shot 3-new-number
} finally { Stop-Soda }

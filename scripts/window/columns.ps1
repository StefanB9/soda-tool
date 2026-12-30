# Clicks through a contract with several columns and one whose condition gets
# another kind, with screenshots.
param(
    [Parameter(Mandatory)] $Exe, [Parameter(Mandatory)] $Out, [Parameter(Mandatory)] $Book,
    [Parameter(Mandatory)] $Sap, [Parameter(Mandatory)] $Columns, [Parameter(Mandatory)] $Supplier,
    [Parameter(Mandatory)] $Value, [Parameter(Mandatory)] $Column,
    [Parameter(Mandatory)] $Kind, [Parameter(Mandatory)] $Changed
)
. "$PSScriptRoot\helpers.ps1"
try {
    Start-Soda $Exe $Out
    Click "^Choose file" 1; Pick $Sap; Wait-Name "postings up to"
    Click "^Choose file" 2; Pick $Book
    Click "^Contracts"; Pick "`"$Columns`" `"$Kind`""
    Shot 1-supplier
    Choose $Supplier
    Shot 2-conditions
    Row $Value; Shot 3-value
    Click $Column; Shot 4-chosen
    Click "^Let the app decide"; Shot 5-again
    Click ([regex]::Escape((Split-Path $Kind -Leaf))); Shot 6-kind-supplier
    Click "^Yes, this supplier"; Shot 7-kind
    Row $Changed; Shot 8-changed
    Click "^List the cells to change"; Click "^New rows"; Shot 9-new-rows
} finally { Stop-Soda }

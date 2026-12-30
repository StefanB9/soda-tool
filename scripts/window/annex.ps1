# Clicks through an agreement with an annex and German ones: enters conditions,
# goes back to the contract and changes the time, with screenshots.
param(
    [Parameter(Mandatory)] $Exe, [Parameter(Mandatory)] $Out, [Parameter(Mandatory)] $Book,
    [Parameter(Mandatory)] $Sap, [Parameter(Mandatory)] $Annex, [Parameter(Mandatory)] $Supplier,
    [Parameter(Mandatory)] $German
)
. "$PSScriptRoot\helpers.ps1"
try {
    Start-Soda $Exe $Out
    Click "^Choose file" 1; Pick $Sap; Wait-Name "postings up to"
    Click "^Choose file" 2; Pick $Book
    Click "^Contracts"; Pick "`"$Annex`" `"$German`""
    Shot 1-annex
    Choose $Supplier
    Shot 2-conditions
    $name = [regex]::Escape((Split-Path $German -Leaf))
    Click "$name \(1 of"; Shot 3-several-dates
    Click "^Yes, this supplier"; Row "Promotion"; Shot 4-first-date
    Click "^Enter it as a new row"; Shot 5-entered
    Click "Back to the contract"; Shot 6-back
    Click "$name \(3 of"; Row "Additional"; Shot 7-condition
    Click "^Enter it as a new row"; Shot 8-quarter
    Click "^Year to date"; Shot 9-year
} finally { Stop-Soda }

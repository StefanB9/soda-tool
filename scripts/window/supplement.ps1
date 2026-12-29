# Clicks through two supplementary agreements with the same title, with
# screenshots. The second one's invoice date does not exist.
param(
    [Parameter(Mandatory)] $Exe, [Parameter(Mandatory)] $Out, [Parameter(Mandatory)] $Book,
    [Parameter(Mandatory)] $Sap, [Parameter(Mandatory)] $First, [Parameter(Mandatory)] $Second,
    [Parameter(Mandatory)] $Title
)
. "$PSScriptRoot\helpers.ps1"
try {
    Start-Soda $Exe $Out
    Click "^Choose file" 1; Pick $Sap; Wait-Name "^The SAP postings"
    Click "^Choose|^Change" 2; Pick $Book
    Click "^Contracts"; Pick "`"$First`" `"$Second`""
    Click "^Yes, this supplier"
    Row $Title; Shot 1-first
    Click "^Enter it as a new row"; Shot 2-first-row
    Click "^To check"; Click ([regex]::Escape((Split-Path $Second -Leaf)))
    Row $Title; Shot 3-second
    Click "^Enter it as a new row"; Shot 4-second-row
} finally { Stop-Soda }

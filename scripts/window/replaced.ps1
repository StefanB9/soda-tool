# Clicks through the rows that a new contract replaces, with screenshots. The
# workbook has $Drafts of one supplier next to its improbable rows; $Other is
# an unsigned contract of a supplier whose signed rows still count.
param(
    [Parameter(Mandatory)] $Exe, [Parameter(Mandatory)] $Out,
    [Parameter(Mandatory)] $Book, [Parameter(Mandatory)] $Sap, [Parameter(Mandatory)] $Other,
    [Parameter(Mandatory)] [string[]] $Drafts
)
. "$PSScriptRoot\helpers.ps1"
try {
    Start-Soda $Exe $Out
    Click "^Choose file" 1; Pick $Sap; Wait-Name "postings up to"
    Click "^Choose file" 2; Pick $Book
    Click "^Contracts"; Pick $Other
    Click "^Yes, this supplier"; Click "^Not signed yet"
    Click "^Enter \d+ conditions? as drafts"; Shot 1-entered
    Click "^Make \d+ rows? improbable"; Shot 2-improbable
    Click "^Drafts in the workbook"
    foreach ($draft in $Drafts) { Row $draft; Shot "3-$draft"; Click "^It is signed" }
    Shot 4-dropped
    Click "^Put \d+ rows? on the list"; Shot 5-listed
    Click "^To enter"; Shot 6-to-enter
    Click "^Write file"; Pick $Out 1152; Wait-Name "^Written"; Shot 7-written
} finally { Stop-Soda }

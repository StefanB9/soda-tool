# Clicks through entering a draft contract and signing drafts, with screenshots.
# $Same is a draft with a signed row of the same name, $New one without.
param(
    [Parameter(Mandatory)] $Exe, [Parameter(Mandatory)] $Out,
    [Parameter(Mandatory)] $Book, [Parameter(Mandatory)] $Sap, [Parameter(Mandatory)] $Contract,
    [Parameter(Mandatory)] $Same, [Parameter(Mandatory)] $New
)
. "$PSScriptRoot\helpers.ps1"
try {
    Start-Soda $Exe $Out
    Click "^Choose file" 1; Pick $Sap; Wait-Name "postings up to"
    Click "^Choose file" 2; Pick $Book
    Click "^Contracts"; Pick $Contract
    Click "^Yes, this supplier"; Shot 1-signed
    Click "^Not signed yet"; Shot 2-unsigned
    Click "^Enter \d+ conditions as drafts"; Shot 3-entered
    Click "^Drafts in the workbook"; Shot 4-drafts
    Row $Same; Shot 5-same-name; Click "^It is signed"; Shot 6-after
    Row $New; Shot 7-new-number; Click "^It is signed"; Shot 8-next
    Click "^To enter"; Shot 9-to-enter
    Click "^Write file"; Pick $Out 1152; Wait-Name "^Written"; Shot 10-written
} finally { Stop-Soda }

# Clicks through a contract whose supplier has no conditions yet, with
# screenshots. $Known has the supplier in its list of suppliers, $Unknown not.
param(
    [Parameter(Mandatory)] $Exe, [Parameter(Mandatory)] $Out,
    [Parameter(Mandatory)] $Known, [Parameter(Mandatory)] $Unknown, [Parameter(Mandatory)] $Contract
)
. "$PSScriptRoot\helpers.ps1"
try {
    Start-Soda $Exe $Out
    Click "^Choose file" 2; Pick $Unknown
    Click "^Contracts"; Pick $Contract
    Wait-Name "^New supplier"; Shot 1-unknown
    Click "^New supplier"; Shot 2-name
    Click "^Cancel"
    Click "Files$"
    Click "^Choose|^Change" 2; Pick $Known
    Click "^Contracts"; Pick $Contract
    Click "^Yes, this supplier"; Shot 3-known
    Row "Marketing"; Shot 4-condition
    Click "^Enter"; Shot 5-new-row
} finally { Stop-Soda }

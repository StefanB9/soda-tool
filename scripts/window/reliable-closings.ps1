# Shows a closing with its cut-off and with a later one, and what the app says
# after it was interrupted and after a crash. $Quarter is the
# closing, such as "Q3 2026"; $Sap ends after it, at $Later.
param(
    [Parameter(Mandatory)] $Exe, [Parameter(Mandatory)] $Out,
    [Parameter(Mandatory)] $Book, [Parameter(Mandatory)] $Sap, [Parameter(Mandatory)] $Later,
    [Parameter(Mandatory)] $Quarter
)
. "$PSScriptRoot\helpers.ps1"

# Types into the first field of the page.
function Retype($text) {
    $h = $script:soda.MainWindowHandle
    $field = @(Parts $C::Edit)[0]
    Click-At $field ($field.Current.BoundingRectangle.Width - 8)
    foreach ($key in 1..12) { [void][W]::PostMessage($h, 0x100, [IntPtr]8, [IntPtr]::Zero) }
    Start-Sleep -Milliseconds 500
    foreach ($letter in $text.ToCharArray()) {
        [void][W]::PostMessage($h, 0x102, [IntPtr][int]$letter, [IntPtr]::Zero)
    }
    Start-Sleep 2
    "typed $text"
}
function Close-Soda {
    [void][W]::PostMessage($script:soda.MainWindowHandle, 0x10, [IntPtr]::Zero, [IntPtr]::Zero)
    "closed by itself: $($script:soda.WaitForExit(5000))"
    "says that it runs: $(Test-Path "$Out\appdata\soda\running")"
}

try {
    Start-Soda $Exe $Out
    Click "^Choose file" 1; Pick $Sap; Wait-Name "are saved"
    Click "^Choose file" 2; Pick $Book
    Click "^Accruals"; Wait-Name "^Summary"; Click "^$Quarter"
    Shot 1-cut-off
    Click "^After the cut-off"; Shot 2-after; Click "^SAP"; Shot 2b-sap
    Click "^Summary"; Retype $Later; Shot 3-later
    Close-Soda

    Start-Soda $Exe $Out; Stop-Soda; $script:soda.WaitForExit()
    Start-Soda $Exe $Out; Shot 4-interrupted; Close-Soda

    $crashed = Start-Process $Exe -ArgumentList "--crash" -PassThru
    "ended by the crash: $($crashed.WaitForExit(20000)), code $($crashed.ExitCode)"
    foreach ($try in 1..40) {
        Start-Sleep -Milliseconds 250
        $shown = Get-Process | Where-Object { $_.Path -eq $Exe -and $_.MainWindowHandle -ne [IntPtr]::Zero }
        if ($shown) { $script:soda = @($shown)[0]; break }
    }
    Start-Sleep 1; Shot 5-crash; Close-Soda
    Get-ChildItem "$Out\appdata\soda" -Filter "soda*.log" | ForEach-Object { $_.Name }
    Get-Content "$Out\appdata\soda\soda.log" -Tail 3
} finally { Stop-Soda }

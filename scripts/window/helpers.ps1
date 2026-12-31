# Drives the soda window without the mouse. Dot-source it, then use Start-Soda.
$ErrorActionPreference = "Stop"
Add-Type -AssemblyName System.Drawing, UIAutomationClient, UIAutomationTypes
Add-Type @"
using System; using System.Runtime.InteropServices;
public class W {
  [StructLayout(LayoutKind.Sequential)] public struct R { public int L, T, Rt, B; }
  [StructLayout(LayoutKind.Sequential)] public struct P { public int X, Y; }
  [DllImport("user32.dll",CharSet=CharSet.Unicode,EntryPoint="SendMessageW")] public static extern IntPtr SetText(IntPtr h, uint m, IntPtr w, string l);
  [DllImport("user32.dll",CharSet=CharSet.Unicode)] public static extern IntPtr FindWindowEx(IntPtr h, IntPtr after, string c, string t);
  [DllImport("user32.dll")] public static extern IntPtr GetDlgItem(IntPtr h, int id);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out R r);
  [DllImport("user32.dll")] public static extern bool ScreenToClient(IntPtr h, ref P p);
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr dc, uint f);
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
}
"@
[void][W]::SetProcessDPIAware()
$A = [Windows.Automation.AutomationElement]
$T = [Windows.Automation.TreeScope]
$C = [Windows.Automation.ControlType]
$Invoke = [Windows.Automation.InvokePattern]::Pattern

# Starts the program with a database of its own in $Out; the user's stays as it is.
function Start-Soda($Exe, $Out) {
    $script:out = $Out
    New-Item -ItemType Directory -Force "$Out\appdata" | Out-Null
    $env:LOCALAPPDATA = "$Out\appdata"
    $script:soda = Start-Process $Exe -PassThru
    foreach ($try in 1..60) {
        Start-Sleep -Milliseconds 250
        $script:soda.Refresh()
        if ($script:soda.MainWindowHandle -ne [IntPtr]::Zero) { Start-Sleep 1; return }
    }
    throw "the window did not open"
}
function Stop-Soda { if ($script:soda -and -not $script:soda.HasExited) { Stop-Process -Id $script:soda.Id } }

function Is($prop, $value) { New-Object Windows.Automation.PropertyCondition($prop, $value) }
function Root { $A::FromHandle($script:soda.MainWindowHandle) }
function Parts($type) { (Root).FindAll($T::Descendants, (Is $A::ControlTypeProperty $type)) }

function Shot($name) {
    Start-Sleep -Milliseconds 300
    $h = $script:soda.MainWindowHandle
    $r = New-Object W+R; [void][W]::GetWindowRect($h, [ref]$r)
    $b = New-Object Drawing.Bitmap ($r.Rt - $r.L), ($r.B - $r.T)
    $g = [Drawing.Graphics]::FromImage($b); $dc = $g.GetHdc()
    [void][W]::PrintWindow($h, $dc, 2); $g.ReleaseHdc($dc); $b.Save("$script:out\$name.png")
}

# The texts of the window that fit.
function Names($pattern) {
    (Root).FindAll($T::Descendants, [Windows.Automation.Condition]::TrueCondition) |
        ForEach-Object { $_.Current.Name } | Where-Object { $_ -match $pattern } | Select-Object -Unique
}
function Wait-Name($pattern) {
    foreach ($try in 1..120) { if (Names $pattern) { return }; Start-Sleep -Milliseconds 250 }
    throw "never shown: $pattern"
}

# Waits for a button and clicks it.
function Click($pattern, $nth = 0) {
    foreach ($try in 1..60) {
        $all = @((Parts $C::Button) | Where-Object { $_.Current.Name -match $pattern -and $_.Current.IsEnabled })
        if ($all.Count -gt $nth) {
            $name = $all[$nth].Current.Name
            $all[$nth].GetCurrentPattern($Invoke).Invoke()
            Start-Sleep -Milliseconds 700
            return "clicked $name"
        }
        Start-Sleep -Milliseconds 500
    }
    throw "no button: $pattern"
}

# Clicks at the left of a part of the window.
function Click-At($part, $right = 60) {
    $h = $script:soda.MainWindowHandle
    $b = $part.Current.BoundingRectangle
    $p = New-Object W+P; $p.X = [int]($b.X + $right); $p.Y = [int]($b.Y + $b.Height / 2)
    [void][W]::ScreenToClient($h, [ref]$p)
    $at = [IntPtr](($p.Y -shl 16) -bor $p.X)
    foreach ($m in @(0x200, 0), @(0x201, 1), @(0x202, 0)) {
        [void][W]::PostMessage($h, $m[0], [IntPtr]$m[1], $at); Start-Sleep -Milliseconds 60
    }
    Start-Sleep -Milliseconds 700
}

# Clicks a table row, to the right of a ticket's link.
function Row($pattern) {
    $r = @((Parts $C::DataItem) | Where-Object { $_.Current.Name -match $pattern })[0]
    if (-not $r) { throw "no row: $pattern" }
    Click-At $r 160
    "row $($r.Current.Name)"
}

# Opens the first list to choose from, types into its search and takes the
# first item that fits.
function Choose($text) {
    $list = @(Parts $C::ComboBox)[0]
    if (-not $list) { throw "no list" }
    Click-At $list
    foreach ($letter in $text.ToCharArray()) {
        [void][W]::PostMessage($script:soda.MainWindowHandle, 0x102, [IntPtr][int]$letter, [IntPtr]::Zero)
    }
    Start-Sleep 1
    $fits = [regex]::Escape($text)
    $item = @((Parts $C::ListItem) | Where-Object { $_.Current.Name -match $fits })[0]
    if (-not $item) { throw "no item: $text" }
    Click-At $item
    "chose $text"
}

# Answers a file window (box 1148) or a folder window (box 1152).
function Pick($path, $box = 1148) {
    $own = New-Object Windows.Automation.AndCondition((Is $A::ClassNameProperty "#32770"), (Is $A::ProcessIdProperty $script:soda.Id))
    foreach ($try in 1..40) {
        Start-Sleep -Milliseconds 500
        $d = (Root).FindFirst($T::Descendants, (Is $A::ClassNameProperty "#32770"))
        if (-not $d) { $d = $A::RootElement.FindFirst($T::Children, $own) }
        if (-not $d) { continue }
        $dialog = [IntPtr]$d.Current.NativeWindowHandle
        $edit = [W]::GetDlgItem($dialog, $box)
        # The file name box is an edit inside two combo boxes.
        foreach ($kind in "ComboBox", "Edit") {
            $inner = [W]::FindWindowEx($edit, [IntPtr]::Zero, $kind, $null)
            if ($inner -ne [IntPtr]::Zero) { $edit = $inner }
        }
        $ok = [W]::GetDlgItem($dialog, 1)
        if ($edit -eq [IntPtr]::Zero -or $ok -eq [IntPtr]::Zero) { continue }
        [void][W]::SetText($edit, 0xC, [IntPtr]::Zero, $path)
        Start-Sleep -Milliseconds 300
        [void][W]::PostMessage($ok, 0xF5, [IntPtr]::Zero, [IntPtr]::Zero)
        Start-Sleep 1
        return "picked a path"
    }
    throw "the file window cannot be used"
}

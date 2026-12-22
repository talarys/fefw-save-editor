# Checks that the title-bar controls get clicks on Windows.
#
# The kit marks the whole title bar as the window's drag area. A control there that is not
# in an `occlude`d box answers WM_NCHITTEST with HTCAPTION (2): Windows then starts a window
# move on the press and eats the release, so the click never arrives. The in-process driver
# and headless tests cannot see this, so this script asks Windows directly.
#
# Needs a driver build (`cargo build -p fefw-app --features driver`) and fixtures/run
# (`tools/smoke-copy.ps1`). Prints one line per control; every one must say 1 (client).
param([string[]]$Labels = @('Save', 'Undo (Ctrl+Z)', 'Redo (Ctrl+Y)'))
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$exe = Join-Path $root 'target\debug\fefw-save-editor.exe'
$appdata = Join-Path ([IO.Path]::GetTempPath()) 'fefw-hittest-appdata'
New-Item -ItemType Directory -Force $appdata | Out-Null

Add-Type @"
using System; using System.Runtime.InteropServices;
public static class HitTest {
  [DllImport("user32.dll")] public static extern IntPtr SendMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
}
"@

$psi = New-Object Diagnostics.ProcessStartInfo $exe, '--dir fixtures/run'
$psi.WorkingDirectory = $root
$psi.UseShellExecute = $false
$psi.RedirectStandardInput = $true
$psi.RedirectStandardOutput = $true
$psi.EnvironmentVariables['GPUI_KIT_DRIVER'] = 'stdin'
$psi.EnvironmentVariables['GPUI_KIT_DRIVER_SIZE'] = '1200x800'
$psi.EnvironmentVariables['APPDATA'] = $appdata
$p = [Diagnostics.Process]::Start($psi)
function Send-Driver($line) { $p.StandardInput.WriteLine($line); $p.StandardOutput.ReadLine() }

Send-Driver 'wait 5000' | Out-Null
$bad = 0
foreach ($l in $Labels) {
    $reply = Send-Driver "move label:'$l'"
    if ($reply -notmatch '"ok":true') { $bad++ }
    Start-Sleep -Milliseconds 300
    $p.Refresh()
    $h = $p.MainWindowHandle
    $r = New-Object HitTest+RECT; [void][HitTest]::GetWindowRect($h, [ref]$r)
    $x = [int](($r.L + $r.R) / 2); $y = [int](($r.T + $r.B) / 2)
    $res = [HitTest]::SendMessage($h, 0x84, [IntPtr]::Zero, [IntPtr](($y -shl 16) -bor ($x -band 0xFFFF)))
    if ($res -ne 1) { $bad++ }
    "{0,-16} NCHITTEST={1} {2}" -f $l, $res, $reply
}
Send-Driver 'quit' | Out-Null
$p.WaitForExit(10000) | Out-Null
if ($bad) { Write-Error "$bad title-bar control(s) answer as caption" } else { 'ok: all title-bar controls are client area' }

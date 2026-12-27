# Uses the program as a person would, on Windows. With -Mouse it moves the real pointer.
param([string]$Program = 'target\debug\cubbyhole.exe', [string]$Folder = "$PWD\desk", [switch]$Mouse, [string]$Photos = '')
$ErrorActionPreference = 'Stop'
$env:CUBBYHOLE_HOME = $Folder; $env:CUBBYHOLE_EDITOR = 'where.exe'
Add-Type -AssemblyName System.Drawing
Add-Type @"
using System; using System.Text; using System.Collections.Generic; using System.Runtime.InteropServices;
public class Pane {
  public delegate bool F(IntPtr h, IntPtr l); [StructLayout(LayoutKind.Sequential)] public struct R { public int L, T, Right, B; }
  [DllImport("user32.dll")] static extern bool EnumWindows(F f, IntPtr l);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint p);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out R r);
  [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr dc, uint f);
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  public static Dictionary<string, IntPtr> Of(uint pid) {
    var d = new Dictionary<string, IntPtr>();
    EnumWindows((h, l) => { uint p; GetWindowThreadProcessId(h, out p); if (p == pid && IsWindowVisible(h)) { var t = new StringBuilder(99); GetWindowText(h, t, 99); d[t.ToString()] = h; } return true; }, IntPtr.Zero);
    return d;
  }
}
"@
[void][Pane]::SetProcessDPIAware()
$script:bad = 0
function Test-That($what, $ok) { if ($ok) { "ok    $what" } else { "WRONG $what"; $script:bad = 1 } }
function Get-Names { ([Pane]::Of($app.Id).Keys | Where-Object { $_ } | Sort-Object) -join ' ' }
function Get-Place($n) { $r = New-Object Pane+R; [void][Pane]::GetWindowRect([Pane]::Of($app.Id)[$n], [ref]$r); $r }
function Get-Width($n) { $r = Get-Place $n; $r.Right - $r.L }
function Send-To($n, $m, $x, $y, $w) { [void][Pane]::PostMessage([Pane]::Of($app.Id)[$n], $m, [IntPtr]$w, [IntPtr](($y -shl 16) -bor $x)); Start-Sleep -Milliseconds 90 }
function Send-Click($n, $x, $y, [switch]$Right) { if ($Right) { Send-To $n 0x204 $x $y 2; Send-To $n 0x205 $x $y 0 } else { Send-To $n 0x201 $x $y 1; Send-To $n 0x202 $x $y 0 }; Start-Sleep -Milliseconds 400 }
function Save-Pane($n, $as) {
  if (-not $Photos) { return }
  $r = Get-Place $n; $b = New-Object Drawing.Bitmap ($r.Right - $r.L), ($r.B - $r.T); $g = [Drawing.Graphics]::FromImage($b)
  $dc = $g.GetHdc(); [void][Pane]::PrintWindow([Pane]::Of($app.Id)[$n], $dc, 2); $g.ReleaseHdc($dc); $b.Save("$Photos\live-$as.png")
}
function Get-Count { (Get-Content "$Folder\kept\Tally.json" -Raw | ConvertFrom-Json).memory.count }

$app = Start-Process $Program -PassThru; Start-Sleep 3
try {
  Test-That 'the first time it has three widgets' ((Get-Names) -eq 'Calendar Clock Computer')
  Test-That 'Computer asks first' ((Get-Width Computer) -eq 270)
  Send-Click Computer 130 150; Start-Sleep 1; Test-That 'Computer draws after Allow' ((Get-Width Computer) -eq 230)
  foreach ($w in 'Tally', 'Weather', 'Stars') { & $Program add $w | Out-Null; Start-Sleep -Milliseconds 300 }; Start-Sleep 2
  Send-Click Weather 130 85; Send-Click Stars 130 85; Start-Sleep 4
  Test-That 'Weather and Stars draw after Allow' ((Get-Width Weather) -eq 170 -and (Get-Width Stars) -eq 200)
  Save-Pane Computer computer
  # The answer of the site must reach the widget. Some networks take their time.
  [IO.File]::WriteAllText("$Folder\Probe.widget", @'
//! needs: web api.open-meteo.com
//! every: 5s
fn draw() {
    this.degrees = web("https://api.open-meteo.com/v1/forecast?latitude=51.51&longitude=-0.13&current=temperature_2m")?.current?.temperature_2m;
    text(this.degrees ?? "...", #{size: 40, width: 200, height: 60, fill: "#eeb932", click: "keep"})
}
fn click(name) { }
'@); Start-Sleep 2; Send-Click Probe 130 85
  foreach ($i in 1..15) { Start-Sleep 2; Send-Click Probe 100 30; $degrees = (Get-Content "$Folder\kept\Probe.json" -Raw | ConvertFrom-Json).memory.degrees; if ($null -ne $degrees) { break } }
  Test-That "an answer from the web arrives: $degrees degrees" ($null -ne $degrees); Remove-Item "$Folder\Probe.widget"; Start-Sleep 1
  Test-That 'a deleted file closes its widget' (-not (Get-Names).Contains('Probe'))
  Save-Pane Weather weather; Save-Pane Stars stars
  1..3 | ForEach-Object { Send-Click Tally 120 150 }; Test-That 'three clicks are counted' ((Get-Count) -eq 3)
  $code = [IO.File]::ReadAllText("$Folder\Tally.widget"); [IO.File]::WriteAllText("$Folder\Tally.widget", 'fn draw( {'); Start-Sleep 2
  Test-That 'Tally shows its mistake' ((Get-Width Tally) -eq 270); Save-Pane Tally mistake
  Set-Content "$Folder\Tally.widget" $code -Encoding utf8; Start-Sleep 2; Send-Click Tally 120 150
  Test-That 'Tally still remembers after a mistake' ((Get-Count) -eq 4)
  Send-Click Calendar 20 20 -Right; Test-That 'Calendar shows its menu' ((Get-Width Calendar) -eq 270)
  Send-Click Calendar 130 103; Test-That 'Calendar is put away' (-not (Get-Names).Contains('Calendar'))
  & $Program show Calendar; Start-Sleep 2; Test-That 'Calendar comes back' ((Get-Names).Contains('Calendar'))
  $again = Start-Process $Program -PassThru -Wait; Test-That 'a second copy closes by itself' ($again.ExitCode -eq 1)
  if ($Mouse) {
    $r = Get-Place Clock; [void][Pane]::SetCursorPos($r.L + 20, $r.T + 20); Send-To Clock 0x201 20 20 1
    foreach ($p in 300, 120) { [void][Pane]::SetCursorPos($p, $p); Send-To Clock 0x200 20 20 1 }
    Send-To Clock 0x202 20 20 0; $r = Get-Place Clock; Test-That "Clock moved to 100,100 (it is at $($r.L),$($r.T))" ($r.L -eq 100 -and $r.T -eq 100)
  }
  $app.Refresh(); $before = $app.TotalProcessorTime.TotalMilliseconds; Start-Sleep 20; $app.Refresh()
  "six widgets: $([math]::Round(($app.TotalProcessorTime.TotalMilliseconds - $before) / 200, 2))% of a core, $([math]::Round($app.WorkingSet64 / 1MB)) MB"
  Send-Click Clock 20 20 -Right; Send-Click Clock 130 143; [void]$app.WaitForExit(3000); Test-That 'it closes from the menu' $app.HasExited
} finally { if (-not $app.HasExited) { Stop-Process -Id $app.Id } }
exit $script:bad

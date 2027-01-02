# Answers a native dialog of the given process (used by desktop-window.mjs). Without a button name the dialog
# is closed.
param([int]$Process, [string]$Title, [string]$Button, [string]$Picture)
$ErrorActionPreference = "Stop"
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, System.Drawing
Add-Type -ReferencedAssemblies System.Drawing @"
using System; using System.Drawing; using System.Runtime.InteropServices;
public static class Shot {
  [DllImport("user32.dll")] static extern bool PrintWindow(IntPtr w, IntPtr dc, uint flags);
  [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr w, out Rect r);
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] static extern bool PostMessage(IntPtr w, uint message, IntPtr a, IntPtr b);
  public static void Press(IntPtr button) { PostMessage(button, 0x00F5, IntPtr.Zero, IntPtr.Zero); }
  public static void Close(IntPtr w) { PostMessage(w, 0x0010, IntPtr.Zero, IntPtr.Zero); }
  struct Rect { public int L, T, R, B; }
  struct Input { public uint Size, Time; }
  [DllImport("user32.dll")] static extern bool GetLastInputInfo(ref Input i);
  public static uint Idle() { var i = new Input { Size = 8 }; GetLastInputInfo(ref i); return unchecked((uint)Environment.TickCount - i.Time); }
  public static void Take(IntPtr w, string file) {
    Rect r; GetWindowRect(w, out r);
    // Right after it opened it can still be without a size.
    for (int i = 0; i < 20 && (r.R <= r.L || r.B <= r.T); i++) { System.Threading.Thread.Sleep(100); GetWindowRect(w, out r); }
    using (var b = new Bitmap(r.R - r.L, r.B - r.T)) {
      using (var g = Graphics.FromImage(b)) { var dc = g.GetHdc(); PrintWindow(w, dc, 2); g.ReleaseHdc(dc); }
      b.Save(file);
    }
  }
}
"@
[void][Shot]::SetProcessDPIAware()
$ui = [System.Windows.Automation.AutomationElement]
$scope = [System.Windows.Automation.TreeScope]
function Test-Is($property, $value) { New-Object System.Windows.Automation.PropertyCondition($property, $value) }
$mine = Test-Is $ui::ProcessIdProperty $Process
$named = New-Object System.Windows.Automation.AndCondition($mine, (Test-Is $ui::NameProperty $Title), (Test-Is $ui::ControlTypeProperty ([System.Windows.Automation.ControlType]::Window)))
$whole = New-Object System.Windows.Automation.AndCondition($named, (Test-Is $ui::IsWindowPatternAvailableProperty $true))
# It is found before its size and buttons are there, and can be replaced while it opens.
function Find-Question {
  for ($i = 0; $i -lt 40; $i++) {
    Start-Sleep -Milliseconds 200
    try {
      foreach ($top in $ui::RootElement.FindAll($scope::Children, $mine)) {
        $found = $top.FindFirst($scope::Subtree, $whole)
        if (-not $found -or $found.Current.BoundingRectangle.IsEmpty) { continue }
        $all = $found.FindAll($scope::Descendants, (Test-Is $ui::ClassNameProperty "CCPushButton"))
        if ($all.Count -and (-not $Button -or ($all | Where-Object { $_.Current.Name -eq $Button }))) { return $found }
      }
    } catch { $script:trouble = "$_" }
  }
}
$trouble = ""
# A person at the computer can answer first.
function Get-Reason { "$([Shot]::Idle()) ms since the mouse or keyboard was used; $trouble" }
$question = Find-Question
if (-not $question) { throw "no question; $(Get-Reason)" }
Start-Sleep -Milliseconds 300
# The first one may be gone by now.
$question = Find-Question
if (-not $question) { throw "the question is gone; $(Get-Reason)" }
if ($Picture) { [Shot]::Take([IntPtr]$question.Current.NativeWindowHandle, $Picture) }
# Buttons are exposed as panes, so check the class name.
$buttons = $question.FindAll($scope::Descendants, (Test-Is $ui::ClassNameProperty "CCPushButton"))
$names = @($buttons | ForEach-Object { $_.Current.Name })
$texts = @($question.FindAll($scope::Descendants, (Test-Is $ui::ControlTypeProperty ([System.Windows.Automation.ControlType]::Text))) | ForEach-Object { $_.Current.Name })
if ($Button) {
  $found = $buttons | Where-Object { $_.Current.Name -eq $Button } | Select-Object -First 1
  if (-not $found) { throw "no such button" }
  [Shot]::Press([IntPtr]$found.Current.NativeWindowHandle)
} else {
  # Does not wait for the window, which can be gone before the pattern's Close returns.
  [Shot]::Close([IntPtr]$question.Current.NativeWindowHandle)
}
$out = ConvertTo-Json -Compress @{ buttons = $names; text = ($texts -join "`n") }
[Convert]::ToBase64String([Text.Encoding]::UTF8.GetBytes($out))

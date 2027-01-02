# Picks a folder in a native dialog of the given process (used by desktop-window.mjs). Without a folder the
# dialog is cancelled.
param([int]$Process, [string]$Title, [string]$Folder)
$ErrorActionPreference = "Stop"
Add-Type @"
using System; using System.Runtime.InteropServices;
public static class Folder {
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr FindWindowEx(IntPtr parent, IntPtr after, string kind, string title);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr w, out int process);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr w);
  [DllImport("user32.dll")] static extern IntPtr GetDlgItem(IntPtr w, int id);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr SendMessage(IntPtr w, uint message, IntPtr a, string b);
  [DllImport("user32.dll")] static extern bool PostMessage(IntPtr w, uint message, IntPtr a, IntPtr b);
  const int Name = 1152;
  public static IntPtr Find(int process, string title) {
    IntPtr w = IntPtr.Zero;
    while ((w = FindWindowEx(IntPtr.Zero, w, "#32770", title)) != IntPtr.Zero) {
      int owner; GetWindowThreadProcessId(w, out owner);
      if (owner == process && IsWindowVisible(w) && GetDlgItem(w, Name) != IntPtr.Zero) return w;
    }
    return IntPtr.Zero;
  }
  public static void Enter(IntPtr w, string folder) { SendMessage(GetDlgItem(w, Name), 0x000C, IntPtr.Zero, folder); }
  public static void Press(IntPtr w, int id) { PostMessage(GetDlgItem(w, id), 0x00F5, IntPtr.Zero, IntPtr.Zero); }
}
"@
function Wait-For([scriptblock]$What, [string]$Trouble) {
  for ($i = 0; $i -lt 50; $i++) {
    $got = & $What
    if ($got) { return $got }
    Start-Sleep -Milliseconds 200
  }
  throw $Trouble
}
$w = Wait-For { $f = [Folder]::Find($Process, $Title); if ($f -ne [IntPtr]::Zero) { $f } } "no dialog"
Start-Sleep -Milliseconds 700
if ($Folder) { [Folder]::Enter($w, $Folder) }
[Folder]::Press($w, $(if ($Folder) { 1 } else { 2 }))
[void](Wait-For { [Folder]::Find($Process, $Title) -eq [IntPtr]::Zero } "the dialog stays open")

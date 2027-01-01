# Closes the app window like its close button does. Prints True if there was one.
#
# The process also has an invisible event window, which MainWindowHandle may return.
param([int]$Process)
Add-Type @"
using System; using System.Text; using System.Runtime.InteropServices;
public static class Closing {
  delegate bool Each(IntPtr w, IntPtr l);
  [DllImport("user32.dll")] static extern bool EnumWindows(Each e, IntPtr l);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr w, out uint p);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr w, StringBuilder s, int n);
  [DllImport("user32.dll")] static extern bool PostMessage(IntPtr w, uint message, IntPtr a, IntPtr b);
  public static bool Ask(uint id) {
    bool done = false;
    EnumWindows((w, l) => {
      uint p; GetWindowThreadProcessId(w, out p);
      var name = new StringBuilder(100); GetClassName(w, name, 100);
      if (p == id && name.ToString() == "Tauri Window") done = PostMessage(w, 0x0010, IntPtr.Zero, IntPtr.Zero);
      return !done;
    }, IntPtr.Zero);
    return done;
  }
}
"@
[Closing]::Ask($Process)

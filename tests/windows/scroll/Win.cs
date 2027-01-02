using System;
using System.Drawing;
using System.Runtime.InteropServices;
using System.Text;

// Window messages target the disposable child. The document-focus scenario
// needs a real Escape press because PostMessage cannot set physical key state.
static class Win
{
    [DllImport("user32.dll")] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr mode);
    [DllImport("user32.dll")] public static extern bool AllowSetForegroundWindow(int pid);
    [DllImport("user32.dll")] public static extern bool AttachThreadInput(int from, int to, bool attach);
    [DllImport("user32.dll")] public static extern IntPtr SetFocus(IntPtr window);
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr w);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern IntPtr GetDlgItem(IntPtr parent, int id);
    [DllImport("user32.dll")] public static extern IntPtr GetAncestor(IntPtr w, int flag);
    [DllImport("user32.dll")] public static extern IntPtr WindowFromPoint(Point p);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr w);
    [StructLayout(LayoutKind.Sequential)]
    public struct Rect { public int Left, Top, Right, Bottom; }
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr w, out Rect r);
    [DllImport("user32.dll")] public static extern uint GetClipboardSequenceNumber();
    [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr w);
    [DllImport("user32.dll")] public static extern uint MapVirtualKey(uint vk, uint type);
    [DllImport("user32.dll")] public static extern short GetAsyncKeyState(int vk);
    [DllImport("user32.dll")] public static extern void keybd_event(byte vk, byte scan, uint flags, UIntPtr info);
    [DllImport("user32.dll")] public static extern int GetWindowThreadProcessId(IntPtr w, out int pid);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetClassName(IntPtr w, StringBuilder b, int n);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetWindowText(IntPtr w, StringBuilder b, int n);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr SendMessageTimeout(
        IntPtr w, uint msg, IntPtr wp, string lp, uint flags, uint ms, out IntPtr result);
    [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr w, int msg, IntPtr wp, IntPtr lp);
    public delegate bool Visitor(IntPtr w, IntPtr unused);
    [DllImport("user32.dll")] public static extern bool EnumWindows(Visitor f, IntPtr p);
    [DllImport("user32.dll")] public static extern bool EnumChildWindows(IntPtr w, Visitor f, IntPtr p);
    public static bool Owns(IntPtr w, int pid)
    {
        int owner;
        return w != IntPtr.Zero && GetWindowThreadProcessId(w, out owner) != 0 && owner == pid;
    }

    public static string Text(IntPtr w)
    {
        var b = new StringBuilder(120);
        GetWindowText(w, b, b.Capacity);
        return b.ToString();
    }

    public static IntPtr Find(int pid, string cls, string title, IntPtr parent, bool visibleOnly = true)
    {
        IntPtr found = IntPtr.Zero;
        Visitor match = delegate(IntPtr w, IntPtr unused) {
            if (!Owns(w, pid) || (visibleOnly && !IsWindowVisible(w))) return true;
            var b = new StringBuilder(100);
            GetClassName(w, b, b.Capacity);
            if (cls != null && b.ToString() != cls) return true;
            if (title != null && Text(w) != title) return true;
            found = w;
            return false;
        };
        if (parent == IntPtr.Zero) EnumWindows(match, IntPtr.Zero);
        else EnumChildWindows(parent, match, IntPtr.Zero);
        return found;
    }
}

using System;
using Point = System.Drawing.Point;
using System.Runtime.InteropServices;
using System.Windows.Interop;

namespace Bloom;

internal sealed class WindowsShell : IDisposable
{
    [DllImport("user32.dll")] private static extern bool RegisterHotKey(nint hwnd, int id, uint modifiers, uint key);
    [DllImport("user32.dll")] private static extern bool UnregisterHotKey(nint hwnd, int id);
    [DllImport("user32.dll")] private static extern short GetAsyncKeyState(int key);

    private readonly HwndSource source;
    private readonly Action<Point> pressed;
    private int id;
    public bool Registered => id != 0;

    public WindowsShell(nint hwnd, Action<Point> pressed)
    {
        source = HwndSource.FromHwnd(hwnd)!;
        this.pressed = pressed;
        source.AddHook(HandleMessage);
    }

    private nint HandleMessage(nint hwnd, int msg, nint wparam, nint lparam, ref bool handled)
    {
        if (msg == 0x0312 && wparam == id && id != 0)
        {
            handled = true;
            var point = System.Windows.Forms.Cursor.Position;
            source.Dispatcher.InvokeAsync(() => pressed(point));
        }
        return 0;
    }

    public bool TryRegister(Preferences p)
    {
        int next = id == 10 ? 11 : 10;
        uint mods = 0x4000u | 1u | (p.UseControl ? 2u : 0u);
        if (!RegisterHotKey(source.Handle, next, mods, p.Hotkey)) return false;
        if (Registered) UnregisterHotKey(source.Handle, id);
        id = next;
        return true;
    }

    public static bool IsHeld(Preferences p) => GetAsyncKeyState(p.Hotkey) < 0 &&
        GetAsyncKeyState(0x12) < 0 && (!p.UseControl || GetAsyncKeyState(0x11) < 0);

    public void Dispose()
    {
        if (Registered) UnregisterHotKey(source.Handle, id);
        source.RemoveHook(HandleMessage);
    }
}

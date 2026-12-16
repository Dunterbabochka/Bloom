using System;
using Point = System.Drawing.Point;
using System.Runtime.InteropServices;
using System.Windows.Forms;
using System.Windows.Threading;

namespace Bloom;

internal sealed class WindowsShell : NativeWindow, IDisposable
{
    [DllImport("user32.dll")] private static extern bool RegisterHotKey(nint hwnd, int id, uint modifiers, uint key);
    [DllImport("user32.dll")] private static extern bool UnregisterHotKey(nint hwnd, int id);
    [DllImport("user32.dll")] private static extern short GetAsyncKeyState(int key);

    private readonly Dispatcher dispatcher = Dispatcher.CurrentDispatcher;
    private readonly Action<Point> pressed;
    private int id;
    public bool Registered => id != 0;

    public WindowsShell(Action<Point> pressed)
    {
        this.pressed = pressed;
        // A message-only HWND has no surface or taskbar entry. The shortcut
        // survives the lifetime of every settings window and overlay.
        CreateHandle(new CreateParams { Parent = (nint)(-3) }); // HWND_MESSAGE
    }

    protected override void WndProc(ref Message message)
    {
        if (message.Msg == 0x0312 && message.WParam == id && id != 0)
        {
            var point = Cursor.Position;
            dispatcher.InvokeAsync(() => pressed(point));
            return;
        }
        base.WndProc(ref message);
    }

    public bool TryRegister(Preferences p)
    {
        int next = id == 10 ? 11 : 10;
        uint mods = 0x4000u | 1u | (p.UseControl ? 2u : 0u);
        if (!RegisterHotKey(Handle, next, mods, p.Hotkey)) return false;
        if (Registered) UnregisterHotKey(Handle, id);
        id = next;
        return true;
    }

    public static bool IsHeld(Preferences p) => GetAsyncKeyState(p.Hotkey) < 0 &&
        GetAsyncKeyState(0x12) < 0 && (!p.UseControl || GetAsyncKeyState(0x11) < 0);

    public void Dispose()
    {
        if (Registered) UnregisterHotKey(Handle, id);
        id = 0;
        if (Handle != 0) DestroyHandle();
    }
}

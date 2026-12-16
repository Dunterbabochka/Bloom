using System;
using System.IO;
using System.Runtime.InteropServices;
using System.Threading;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Input;
using System.Windows.Interop;
using System.Windows.Media;
using System.Windows.Threading;
using Forms = System.Windows.Forms;

namespace Bloom;

internal sealed class Overlay : Window
{
    [DllImport("user32.dll")] private static extern int GetWindowLong(nint h, int index);
    [DllImport("user32.dll")] private static extern int SetWindowLong(nint h, int index, int style);
    [DllImport("user32.dll")] private static extern bool SetWindowPos(nint h, nint after, int x, int y, int width, int height, uint flags);

    private readonly Wheel menu = new();
    private static readonly SemaphoreSlim ThumbnailSlot = new(1,1);
    private readonly DispatcherTimer release = new() { Interval = TimeSpan.FromMilliseconds(16) };
    private readonly Preferences options;
    private readonly string file;
    private readonly Action<string> warn;
    private readonly bool held;
    private System.Drawing.Point origin;
    private bool finished;
    internal bool Busy { get; private set; }

    internal Overlay(string path, Preferences preferences, bool fromShortcut, Action<string> warning)
    {
        file = path;
        options = preferences;
        held = fromShortcut;
        warn = warning;
        WindowStyle = WindowStyle.None;
        AllowsTransparency = true;
        Topmost = true;
        ShowInTaskbar = false;
        ResizeMode = ResizeMode.NoResize;
        Background = Brushes.Transparent;
        double scale = options.Scale / 100d;
        Width = Height = 300 * scale;
        menu.Zoom = scale;
        menu.HorizontalAlignment = HorizontalAlignment.Center;
        menu.VerticalAlignment = VerticalAlignment.Center;
        menu.ShowMenu(path);
        menu.Cancel = Close;
        menu.Confirm = ConvertFile;
        Content = menu;
        release.Tick += (_, _) => {
            if (!WindowsShell.IsHeld(options))
            {
                release.Stop();
                var now = Forms.Cursor.Position;
                if (Math.Abs(now.X-origin.X) < 5 && Math.Abs(now.Y-origin.Y) < 5) Close();
                else menu.Submit();
            }
        };
        Closed += (_, _) => release.Stop();
        Deactivated += (_, _) => { if (!Busy && !finished && IsVisible) Close(); };
        KeyDown += (_, e) => { if (e.Key == Key.Escape && !Busy) Close(); };
        MouseRightButtonUp += (_, _) => { if (!Busy) Close(); };
        MouseLeftButtonUp += (_, _) => { if (!Busy && !finished && IsVisible && !menu.HasTarget) Close(); };
        Closing += (_, e) => e.Cancel = Busy;
    }

    public void Open(System.Drawing.Point cursor)
    {
        origin = cursor;
        var area = Forms.Screen.FromPoint(cursor).WorkingArea;
        var hwnd = new WindowInteropHelper(this).EnsureHandle();
        // Move onto the target monitor first so WPF picks up its DPI.
        SetWindowPos(hwnd, 0, cursor.X, cursor.Y, 0, 0, 0x0015);
        var dpi = VisualTreeHelper.GetDpi(this);
        int radius = (int)Math.Ceiling(Width * dpi.DpiScaleX / 2);
        int x = Math.Clamp(cursor.X, area.Left+radius, Math.Max(area.Left+radius,area.Right-radius));
        int y = Math.Clamp(cursor.Y, area.Top+radius, Math.Max(area.Top+radius,area.Bottom-radius));
        SetWindowPos(hwnd, 0, x-radius, y-radius, 0, 0, 0x0015);
        Show();
        Activate();
        if (held) release.Start();
        _ = LoadThumbnail();
    }

    private async Task LoadThumbnail()
    {
        if (!ThumbnailSlot.Wait(0)) return;
        try
        {
            var thumb = await Task.Run(() => Conversion.Preview(file));
            if (thumb != null && IsVisible && !Busy) menu.SetThumbnail(thumb);
        }
        catch { /* Leave the format icon in place if Windows cannot load a thumbnail. */ }
        finally { ThumbnailSlot.Release(); }
    }

    private async void ConvertFile(string format, int preset)
    {
        if (Busy || finished) return;
        Busy = true;
        release.Stop();
        var hwnd = new WindowInteropHelper(this).Handle;
        SetWindowLong(hwnd,-20,GetWindowLong(hwnd,-20) | 0x20 | 0x08000000);
        string label = Conversion.TypeOf(file) + " → " + format;
        menu.Opacity = 0;
        menu.BeginAnimation(OpacityProperty,null);
        int current = 0;
        int displayed = -1;
        var updates = new DispatcherTimer { Interval = TimeSpan.FromMilliseconds(100) };
        void Refresh()
        {
            int next = Volatile.Read(ref current);
            if (next != displayed) menu.ShowStatus(displayed = next,label);
        }
        updates.Tick += (_,_) => Refresh();
        try
        {
            var job = Task.Run(() => Conversion.Run(file,format,preset,options.ReplaceOriginal,
                n => { if (n < 100) Volatile.Write(ref current,n); }));
            if (await Task.WhenAny(job,Task.Delay(300)) != job)
            {
                Refresh();
                updates.Start();
                menu.Opacity = 1;
            }
            var result = await job;
            updates.Stop();
            finished = true;
            Busy = false;
            menu.ShowStatus(100,Path.GetFileName(result.Path));
            menu.Opacity = 1;
            if (result.Warning != null) warn(result.Warning);
            await Task.Delay(1500);
        }
        catch (Exception ex)
        {
            updates.Stop();
            Busy = false;
            finished = true;
            warn("Конвертация не выполнена. " + ex.Message);
        }
        finally { if (IsVisible) Close(); }
    }
}

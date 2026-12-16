using System;
using System.IO;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Automation;
using System.Windows.Threading;
using Microsoft.Win32;
using Point = System.Drawing.Point;

namespace Bloom;

// Explorer's IShellBrowser.GetWindow requires an STA. Keep it off the WPF
// thread and let the dispatcher sleep between hotkeys instead of polling.
internal sealed class HoverWorker : IDisposable
{
    private readonly TaskCompletionSource<Dispatcher> ready = new(TaskCreationOptions.RunContinuationsAsynchronously);

    internal HoverWorker()
    {
        var thread = new Thread(() =>
        {
            ready.SetResult(Dispatcher.CurrentDispatcher);
            Dispatcher.Run();
        }) { IsBackground = true, Name = "Bloom.Shell" };
        thread.SetApartmentState(ApartmentState.STA);
        thread.Start();
    }

    internal async Task<string?> FindAsync(Point point, Action<string>? trace = null)
    {
        var dispatcher = await ready.Task.ConfigureAwait(false);
        return await dispatcher.InvokeAsync(() => {
            try { return HoverFile.At(point,trace); }
            catch (Exception ex) { trace?.Invoke(ex.ToString()); return null; }
        }).Task.ConfigureAwait(false);
    }

    public void Dispose() => ready.Task.GetAwaiter().GetResult().BeginInvokeShutdown(DispatcherPriority.Send);
}

// Nothing is selected, clicked or copied.
internal static class HoverFile
{
    [DllImport("user32.dll")] private static extern nint WindowFromPoint(Point point);
    [DllImport("user32.dll")] private static extern nint GetAncestor(nint hwnd, uint flag);
    [DllImport("user32.dll")] private static extern bool IsChild(nint parent, nint child);
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] private static extern int GetClassName(nint hwnd,StringBuilder name,int size);

    private static string ClassName(nint hwnd)
    {
        var name = new StringBuilder(128);
        GetClassName(hwnd, name, name.Capacity);
        return name.ToString();
    }

    private static string? ItemName(Point point)
    {
        var position = new System.Windows.Point(point.X,point.Y);
        var item = AutomationElement.FromPoint(position);
        // In Details view the deepest hit can be a cell, e.g. date or file size.
        for (int i = 0; i < 7 && item != null; i++)
        {
            var type = item.Current.ControlType;
            if (type == ControlType.ListItem || type == ControlType.DataItem)
            {
                if (!item.Current.BoundingRectangle.Contains(position)) return null;
                return item.Current.Name;
            }
            if (type == ControlType.List || type == ControlType.Window || type == ControlType.TreeItem)
                return null;
            item = TreeWalker.RawViewWalker.GetParent(item);
        }
        return null;
    }

    internal static string? At(Point point, Action<string>? trace = null)
    {
        nint hit = WindowFromPoint(point);
        nint root = GetAncestor(hit,2); // GA_ROOT
        string kind = ClassName(root);
        trace?.Invoke($"root={kind}, hit={ClassName(hit)}");
        bool desktop = kind is "Progman" or "WorkerW";
        if (!desktop && kind is not ("CabinetWClass" or "ExploreWClass")) return null;

        nint view = hit;
        while (view != 0 && view != root && ClassName(view) != "SHELLDLL_DefView")
            view = GetAncestor(view,1);
        trace?.Invoke($"view={ClassName(view)}");
        if (view == 0 || view == root) return null;
        string? name = ItemName(point);
        trace?.Invoke($"item resolved={!string.IsNullOrEmpty(name)}");
        if (string.IsNullOrWhiteSpace(name)) return null;
        bool hidden = Registry.GetValue(@"HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced",
            "HideFileExt", 1) is not 0;

        string? result;
        if (desktop)
        {
            var user = Resolve(Environment.GetFolderPath(Environment.SpecialFolder.DesktopDirectory), name, hidden);
            var shared = Resolve(Environment.GetFolderPath(Environment.SpecialFolder.CommonDesktopDirectory), name, hidden);
            result = user != null && shared != null ? null : user ?? shared;
        }
        else
        {
            string? folder = FolderForView(root,view,trace);
            trace?.Invoke($"folder resolved={!string.IsNullOrEmpty(folder)}");
            result = Resolve(folder,name,hidden);
        }
        // Reject a window/tab that disappeared while the shell was answering.
        return result != null && (hit == view || IsChild(view, hit)) && WindowFromPoint(point) == hit
            ? result : null;
    }

    internal static string? Resolve(string? folder, string name, bool hidden)
    {
        if (string.IsNullOrEmpty(folder) || !Path.IsPathFullyQualified(folder) ||
            string.IsNullOrWhiteSpace(name) || name is "." or ".." ||
            name.IndexOfAny(Path.GetInvalidFileNameChars()) >= 0) return null;
        string path = Path.Combine(folder, name);
        if (Directory.Exists(path)) return null;
        bool exact = File.Exists(path);
        if (!hidden) return exact ? path : null;
        // Never guess between e.g. photo.jpg and photo.png when both read "photo".
        string? match = exact ? path : null;
        try
        {
            foreach (string candidate in Directory.EnumerateFiles(folder,name+".*"))
            {
                if (!string.Equals(Path.GetFileNameWithoutExtension(candidate),name,StringComparison.OrdinalIgnoreCase) ||
                    string.Equals(path,candidate,StringComparison.OrdinalIgnoreCase)) continue;
                if (match != null) return null;
                match = candidate;
            }
        }
        catch (DirectoryNotFoundException) { return null; }
        return match;
    }

    private static object Property(object target, string property, params object[] args) =>
        target.GetType().InvokeMember(property, BindingFlags.GetProperty | BindingFlags.InvokeMethod,
            null, target, args)!;

    private static string? FolderForView(nint root, nint view, Action<string>? trace)
    {
        // ShellWindows includes every Explorer tab, some sharing the same top-level HWND.
        // Match the native view under the pointer before using the tab's folder.
        object windows = Activator.CreateInstance(Type.GetTypeFromCLSID(
            new Guid("9BA05972-F6A8-11CF-A442-00A0C90A8F39"),true)!)!;
        try
        {
            int count = (int)Property(windows,"Count");
            for (int i=0; i<count; i++)
            {
                object? window = null, document = null, folder = null, self = null;
                try
                {
                    window = Property(windows,"Item", i);
                    if (window == null || Convert.ToInt64(Property(window,"HWND")) != root.ToInt64()) continue;
                    trace?.Invoke("matched Explorer window");
                    if (!MatchesView(window,view,trace)) continue;
                    trace?.Invoke("matched tab");
                    document = Property(window,"Document");
                    folder = Property(document,"Folder");
                    self = Property(folder,"Self");
                    return Property(self,"Path") as string;
                }
                catch (COMException ex) { trace?.Invoke(ex.ToString()); }
                catch (InvalidCastException ex) { trace?.Invoke(ex.Message); }
                catch (TargetInvocationException ex) { trace?.Invoke(ex.Message); }
                finally
                {
                    Release(self); Release(folder); Release(document); Release(window);
                }
            }
        }
        finally { Release(windows); }
        return null;
    }

    private static void Release(object? obj)
    {
        if (obj != null && Marshal.IsComObject(obj)) Marshal.ReleaseComObject(obj);
    }

    private static bool MatchesView(object window, nint view, Action<string>? trace)
    {
        Guid service = new("4C96BE40-915C-11CF-99D3-00AA004AE837");
        Guid iid = typeof(IShellBrowser).GUID;
        var provider = (IServiceProvider)window;
        provider.QueryService(ref service,ref iid,out var browser);
        try
        {
            browser.GetWindow(out var tab);
            trace?.Invoke($"browser={ClassName(tab)}, contains view={IsChild(tab,view)}");
            // On untabbed Windows 10 the browser owns the folder view directly.
            if (!IsChild(tab,view)) return false;
            for (var parent = GetAncestor(view,1); parent != 0 && parent != tab; parent = GetAncestor(parent,1))
                if (ClassName(parent) == "ShellTabWindowClass") return false;
            return true;
        }
        finally { Release(browser); }
    }

    [ComImport, Guid("6D5140C1-7436-11CE-8034-00AA006009FA"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    private interface IServiceProvider
    {
        void QueryService(ref Guid service,ref Guid iid,[MarshalAs(UnmanagedType.Interface)] out IShellBrowser browser);
    }

    [ComImport, Guid("000214E2-0000-0000-C000-000000000046"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    private interface IShellBrowser
    {
        void GetWindow(out nint hwnd);
    }
}

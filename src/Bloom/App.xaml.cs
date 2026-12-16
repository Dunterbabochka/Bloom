using System;
using System.IO;
using System.Linq;
using System.Threading;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Interop;
using Microsoft.Win32;
using Forms = System.Windows.Forms;

namespace Bloom;

public partial class App : Application
{
    private readonly PreferenceStore store = new(PreferenceStore.DefaultFolder);
    internal StartupEntry StartupEntry { get; } = new(Environment.ProcessPath!);
    internal Preferences Options { get; private set; } = new();
    internal bool Exiting { get; private set; }
    internal bool HasShortcut => shell?.Registered == true;
    private SettingsWindow settings = null!;
    private WindowsShell? shell;
    private Overlay? overlay;
    private Task<string?>? pendingHit;
    private HoverWorker? worker;
    private Forms.NotifyIcon? tray;
    private Forms.ContextMenuStrip? trayMenu;
    private EventWaitHandle? activate;
    private RegisteredWaitHandle? wait;

    public App() : this(startShell: true) { }

    internal App(bool startShell)
    {
        if (startShell) Startup += StartBloom;
    }

    private void StartBloom(object sender, StartupEventArgs e)
    {
        bool silent = e.Args.Contains("--tray");
        activate = new EventWaitHandle(false, EventResetMode.AutoReset, @"Local\Bloom.Converter.ShowSettings.1", out bool first);
        if (!first)
        {
            if (!silent) activate.Set();
            Shutdown();
            return;
        }

        string? warning = null;
        try { Options = store.Load(); }
        catch (Exception ex) { warning = "Настройки не прочитаны. " + ex.Message; }
        Palette.Apply(Options.Theme);
        settings = new SettingsWindow(this);
        MainWindow = settings;
        shell = new WindowsShell(new WindowInteropHelper(settings).EnsureHandle(), Shortcut);
        worker = new HoverWorker();
        shell.TryRegister(Options);

        trayMenu = new Forms.ContextMenuStrip();
        trayMenu.Items.Add("Настройки", null, (_, _) => ShowSettings());
        trayMenu.Items.Add("Выбрать файл…", null, (_, _) => Dispatcher.InvokeAsync(PickFile));
        trayMenu.Items.Add(new Forms.ToolStripSeparator());
        trayMenu.Items.Add("Выход", null, (_, _) => ExitApp());
        using var stream = GetResourceStream(new Uri("Bloom.ico", UriKind.Relative)).Stream;
        tray = new Forms.NotifyIcon {
            Icon = new System.Drawing.Icon(stream, new System.Drawing.Size(32,32)),
            Text = "Bloom — настройки", ContextMenuStrip = trayMenu, Visible = true
        };
        tray.MouseClick += (_, args) => { if (args.Button == Forms.MouseButtons.Left) ShowSettings(); };
        wait = ThreadPool.RegisterWaitForSingleObject(activate,
            (_, _) => Dispatcher.InvokeAsync(ShowSettings), null, Timeout.Infinite, false);
        SystemEvents.UserPreferenceChanged += OnUserPreference;
        ApplyTheme();
        if (!silent) ShowSettings();
        if (warning != null) Error(warning);
        if (silent && !HasShortcut) Error("Сочетание клавиш занято. Выберите другое в настройках.");
    }

    private void OnUserPreference(object sender, UserPreferenceChangedEventArgs e)
    {
        Dispatcher.InvokeAsync(() => { if (!Exiting && Options.Theme == Appearance.System) ApplyTheme(); });
    }

    private void ApplyTheme()
    {
        if (!Palette.Apply(Options.Theme) && trayMenu?.Renderer is TrayRenderer) return;
        if (trayMenu == null) return;
        trayMenu.BackColor = Palette.IsDark ? System.Drawing.Color.FromArgb(31,37,53) : System.Drawing.Color.White;
        trayMenu.ForeColor = Palette.IsDark ? System.Drawing.Color.White : System.Drawing.Color.Black;
        trayMenu.ShowImageMargin = false;
        if (trayMenu.Renderer is not TrayRenderer) trayMenu.Renderer = new TrayRenderer();
    }

    private sealed class TrayRenderer : Forms.ToolStripProfessionalRenderer
    {
        protected override void OnRenderMenuItemBackground(Forms.ToolStripItemRenderEventArgs e)
        {
            if (e.Item.Selected)
                e.Graphics.Clear(Palette.IsDark ? System.Drawing.Color.FromArgb(58,74,112) : System.Drawing.Color.AliceBlue);
        }
        protected override void OnRenderItemText(Forms.ToolStripItemTextRenderEventArgs e)
        {
            e.TextColor = Palette.IsDark ? System.Drawing.Color.White : System.Drawing.Color.Black;
            base.OnRenderItemText(e);
        }
    }

    private void ShowSettings()
    {
        if (Exiting) return;
        settings.Sync();
        settings.RefreshStartup();
        if (Options.Theme == Appearance.System) ApplyTheme();
        settings.Present();
    }

    internal void Change(Preferences next)
    {
        bool shortcut = next.Hotkey != Options.Hotkey || next.UseControl != Options.UseControl || !HasShortcut;
        if (shortcut && shell != null && !shell.TryRegister(next))
        {
            if (next.Hotkey != Options.Hotkey || next.UseControl != Options.UseControl)
            {
                Error("Эта комбинация занята. Попробуйте другую.");
                settings.Sync();
                return;
            }
        }
        var prior = Options;
        Options = next;
        if (prior.Theme != next.Theme) ApplyTheme();
        settings.Sync();
        SavePreferences(next);
    }

    private async void SavePreferences(Preferences next)
    {
        try { await store.QueueSave(next); }
        catch (Exception ex)
        {
            if (!Exiting && next == Options)
                Error("Настройки применены только до перезапуска. " + ex.Message);
        }
    }

    internal void Error(string message)
    {
        if (settings.IsVisible)
            MessageBox.Show(settings, message, "Bloom", MessageBoxButton.OK, MessageBoxImage.Warning);
        else tray?.ShowBalloonTip(4500, "Bloom", message, Forms.ToolTipIcon.Warning);
    }

    private async void Shortcut(System.Drawing.Point cursor)
    {
        if (overlay != null || Exiting || pendingHit is { IsCompleted: false }) return;
        if (settings.Recording) return;
        // The shell or a network location may answer slowly. Never stall the UI or
        // queue more probes behind a blocked provider. Discard late responses.
        var probe = pendingHit = worker!.FindAsync(cursor);
        if (await Task.WhenAny(probe, Task.Delay(1400)) != probe || Exiting || overlay != null || pendingHit != probe)
            return;
        var file = await probe;
        if (file == null)
        {
            tray?.ShowBalloonTip(2200,"Bloom","Наведите курсор на файл в папке или на рабочем столе. Если имена совпадают, включите показ расширений.", Forms.ToolTipIcon.Info);
            return;
        }
        StartMenu(file, WindowsShell.IsHeld(Options), cursor);
    }

    internal void PickFile()
    {
        if (overlay != null || Exiting) return;
        var dialog = new OpenFileDialog {
            Title = "Bloom — выберите файл",
            Filter = "Изображения и звук|*.png;*.jpg;*.jpeg;*.bmp;*.tiff;*.tif;*.gif;*.ico;*.jxr;*.wav"
        };
        if (dialog.ShowDialog() == true) StartMenu(dialog.FileName, false);
    }

    private void StartMenu(string path, bool held, System.Drawing.Point? cursor = null)
    {
        try
        {
            settings.SaveNow();
            overlay = new Overlay(path, Options, held, Error);
            overlay.Closed += (_, _) => overlay = null;
            overlay.Open(cursor ?? Forms.Cursor.Position);
        }
        catch (Exception ex)
        {
            overlay?.Close();
            overlay = null;
            Error(ex.Message);
        }
    }

    internal async void ExitApp()
    {
        if (Exiting) return;
        if (overlay?.Busy == true) { Error("Дождитесь завершения конвертации."); return; }
        settings.SaveNow();
        Exiting = true;
        overlay?.Close();
        try { await store.Pending; }
        catch (Exception ex) { Error("Не удалось сохранить настройки. " + ex.Message); }
        Shutdown();
    }

    protected override void OnExit(ExitEventArgs e)
    {
        Exiting = true;
        SystemEvents.UserPreferenceChanged -= OnUserPreference;
        wait?.Unregister(null);
        activate?.Dispose();
        shell?.Dispose();
        worker?.Dispose();
        if (tray != null)
        {
            tray.Visible = false;
            tray.Icon?.Dispose();
            tray.Dispose();
        }
        trayMenu?.Dispose();
        base.OnExit(e);
    }
}

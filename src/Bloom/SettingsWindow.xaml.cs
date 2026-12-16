using System;
using System.Windows;
using System.Windows.Input;
using System.Windows.Interop;
using System.Windows.Media;
using System.Windows.Media.Animation;
using System.Windows.Threading;

namespace Bloom;

internal readonly record struct SettingsView(Rect Bounds, bool Maximized, int Preview);

internal partial class SettingsWindow : Window
{
    private readonly App app;
    private bool syncing;
    private bool recording;
    private bool leaving, minimized;
    private bool releasing;
    internal SettingsView View { get; private set; }
    private WindowState restoreTo = WindowState.Normal;
    private int transitionId;
    internal bool Recording => recording;
    private readonly DispatcherTimer saveDelay = new() { Interval = TimeSpan.FromMilliseconds(240) };

    public SettingsWindow(App app, SettingsView? previous = null)
    {
        this.app = app;
        syncing = true;
        InitializeComponent();
        Height = Math.Min(Height, SystemParameters.WorkArea.Height);
        Width = Math.Min(Width, SystemParameters.WorkArea.Width);
        saveDelay.Tick += (_, _) => SaveNow();
        if (previous is { } view)
        {
            if (!view.Bounds.IsEmpty && view.Bounds.Top + 48 >= SystemParameters.VirtualScreenTop &&
                view.Bounds.Top + 48 < SystemParameters.VirtualScreenTop + SystemParameters.VirtualScreenHeight &&
                view.Bounds.Left + Width > SystemParameters.VirtualScreenLeft + 100 &&
                view.Bounds.Left < SystemParameters.VirtualScreenLeft + SystemParameters.VirtualScreenWidth - 100)
            {
                WindowStartupLocation = WindowStartupLocation.Manual;
                Left = view.Bounds.Left;
                Top = view.Bounds.Top;
            }
            if (view.Maximized) WindowState = WindowState.Maximized;
            if (view.Preview == 1) PreviewProgress.IsChecked = true;
            if (view.Preview == 2) PreviewDone.IsChecked = true;
        }
        RefreshPreview();
        Sync();
        SourceInitialized += (_, _) =>
            HwndSource.FromHwnd(new WindowInteropHelper(this).Handle)!.AddHook(SystemCommand);
        StateChanged += (_, _) =>
        {
            if (WindowState == WindowState.Minimized)
            {
                minimized = true;
                return;
            }
            restoreTo = WindowState;
            if (minimized)
            {
                minimized = false;
                AnimateWindow(true);
            }
        };
        Closing += (_, e) => {
            if (app.Exiting || releasing) return;
            e.Cancel = true;
            SaveNow();
            AnimateWindow(false, toTray:true);
        };
        Deactivated += (_, _) => EndDrag();
        Closed += (_, _) => { EndDrag(); saveDelay.Stop(); };
    }

    internal void Present()
    {
        bool wasHidden = !IsVisible;
        if (wasHidden) Show();
        if (WindowState == WindowState.Minimized) WindowState = restoreTo;
        else if (wasHidden || leaving) AnimateWindow(true, toTray:true);
        Activate();
    }

    // Layered WPF windows have no standard DWM minimize animation. Intercept
    // SC_MINIMIZE from the taskbar as well as handling our own title-bar button.
    private nint SystemCommand(nint hwnd, int message, nint command, nint data, ref bool handled)
    {
        if (message == 0x0112 && (command.ToInt64() & 0xFFF0) == 0xF020 && !app.Exiting)
        {
            handled = true;
            Dispatcher.InvokeAsync(() => AnimateWindow(false));
        }
        return 0;
    }

    private void AnimateWindow(bool opening, bool toTray = false)
    {
        if (!opening && (leaving || !IsVisible)) return;
        if (!opening) EndDrag();
        int id = ++transitionId;
        bool reversing = leaving;
        leaving = !opening;
        void ClearAnimations()
        {
            Floats.BeginAnimation(OpacityProperty,null);
            FrameScale.BeginAnimation(ScaleTransform.ScaleXProperty,null);
            FrameScale.BeginAnimation(ScaleTransform.ScaleYProperty,null);
            FrameOffset.BeginAnimation(TranslateTransform.YProperty,null);
        }
        void Complete()
        {
            if (id != transitionId || app.Exiting) return;
            Floats.CacheMode = null;
            if (!opening && toTray)
            {
                // Closing can still be on the stack when animations are disabled.
                // A concurrent request to reopen cancels the queued close.
                Dispatcher.InvokeAsync(() => {
                    if (id != transitionId || app.Exiting) return;
                    View = new(RestoreBounds, restoreTo == WindowState.Maximized,
                        PreviewProgress.IsChecked == true ? 1 : PreviewDone.IsChecked == true ? 2 : 0);
                    releasing = true;
                    Close();
                });
                return;
            }
            if (opening) ClearAnimations();
            else WindowState = WindowState.Minimized;
            leaving = false;
        }

        bool animate = SystemParameters.ClientAreaAnimation && SystemParameters.MinimizeAnimation &&
                       WindowState != WindowState.Minimized;
        double collapsed = toTray ? .82 : .56;
        double drop = ActualHeight * (toTray ? .08 : .22);
        double duration = opening ? 205 : 175;
        var ease = new CubicEase { EasingMode = opening ? EasingMode.EaseOut : EasingMode.EaseIn };
        DoubleAnimation Movement(double current, double small, double normal)
        {
            return new DoubleAnimation(opening && !reversing ? small : current, opening ? normal : small,
                TimeSpan.FromMilliseconds(duration)) { EasingFunction = ease };
        }
        if (animate)
        {
            // Temporary bitmap avoids laying out and drawing all controls for every frame.
            Floats.CacheMode = new BitmapCache();
            var fade = Movement(Floats.Opacity,0,1);
            fade.Completed += (_,_) => Complete();
            FrameScale.BeginAnimation(ScaleTransform.ScaleXProperty, Movement(FrameScale.ScaleX,collapsed,1));
            FrameScale.BeginAnimation(ScaleTransform.ScaleYProperty, Movement(FrameScale.ScaleY,collapsed,1));
            FrameOffset.BeginAnimation(TranslateTransform.YProperty, Movement(FrameOffset.Y,drop,0));
            Floats.BeginAnimation(OpacityProperty,fade);
        }
        else
        {
            Complete();
        }
    }

    private void Minimize(object sender, RoutedEventArgs e) => AnimateWindow(false);
    private void HideSettings(object sender, RoutedEventArgs e) => Close();

    public void Sync()
    {
        syncing = true;
        var p = app.Options;
        ScaleSlider.Value = p.Scale;
        SystemMode.IsChecked = p.Theme == Appearance.System;
        LightMode.IsChecked = p.Theme == Appearance.Light;
        DarkMode.IsChecked = p.Theme == Appearance.Dark;
        Keep.IsChecked = !p.ReplaceOriginal;
        Replace.IsChecked = p.ReplaceOriginal;
        Policy.Text = p.ReplaceOriginal
            ? "После проверки нового файла Bloom отправит оригинал в корзину."
            : "Копия появится рядом с исходником. Если имя занято, Bloom добавит номер.";
        ShowHotkey();
        ApplyScale();
        syncing = false;
    }

    public void RefreshStartup()
    {
        try { Autostart.IsChecked = app.StartupEntry.Enabled; }
        catch (Exception ex) { Autostart.IsEnabled = false; Tip.Text = "Автозапуск недоступен. " + ex.Message; }
    }

    private void ApplyScale()
    {
        double ratio = ScaleSlider.Value / 100;
        Demo.Zoom = ratio;
        Reset.Content = $"{ScaleSlider.Value:0}%  ↺";
        Measurements.Text = $"Меню {210*ratio:0.#} px  ·  Круг {48*ratio:0.#} px";
    }

    private void ScaleChanged(object sender, RoutedPropertyChangedEventArgs<double> e)
    {
        if (syncing) return;
        ApplyScale();
        saveDelay.Stop();
        saveDelay.Start();
    }

    public void SaveNow()
    {
        saveDelay.Stop();
        if (ScaleSlider.Value != app.Options.Scale)
            app.Change(app.Options with { Scale = (int)ScaleSlider.Value });
    }

    private void ChangeOptions(object sender, RoutedEventArgs e)
    {
        if (syncing) return;
        saveDelay.Stop();
        var theme = DarkMode.IsChecked == true ? Appearance.Dark :
            LightMode.IsChecked == true ? Appearance.Light : Appearance.System;
        app.Change(app.Options with { Theme = theme, Scale = (int)ScaleSlider.Value, ReplaceOriginal = Replace.IsChecked == true });
    }

    private void ChangeStartup(object sender, RoutedEventArgs e)
    {
        try { app.StartupEntry.Enabled = Autostart.IsChecked == true; }
        catch (Exception ex) { app.Error("Не удалось изменить автозапуск. " + ex.Message); }
        RefreshStartup();
    }

    private void ResetScale(object sender, RoutedEventArgs e) => ScaleSlider.Value = 100;
    private void ShowPreview(object sender, RoutedEventArgs e) => RefreshPreview();

    private void RefreshPreview()
    {
        if (PreviewMenu.IsChecked == true) Demo.ShowMenu("Фото.jpg", true);
        else if (PreviewProgress.IsChecked == true) Demo.ShowStatus(68,"JPG → PNG");
        else Demo.ShowStatus(100,"Фото.png");
    }

    private void Choose(object sender, RoutedEventArgs e) { SaveNow(); app.PickFile(); }

    private void ShowHotkey()
    {
        var p = app.Options;
        string key = (p.UseControl ? "Ctrl + " : "") + "Alt + " + p.Hotkey;
        Hotkey.Content = key;
        Tip.Text = app.HasShortcut ? $"Наведите курсор на файл и удерживайте {key}."
            : "Комбинация занята. Нажмите на неё, чтобы выбрать другую.";
    }

    private void Record(object sender, RoutedEventArgs e)
    {
        SaveNow();
        recording = true;
        Hotkey.Focus();
        Hotkey.Content = "Нажмите клавиши…";
        Tip.Text = "Alt + буква или Ctrl + Alt + буква. Esc для отмены.";
    }

    private void StopRecording(object sender, KeyboardFocusChangedEventArgs e)
    {
        recording = false;
        ShowHotkey();
    }

    private void KeyPressed(object sender, KeyEventArgs e)
    {
        if (!recording) return;
        e.Handled = true;
        var key = e.Key == Key.System ? e.SystemKey : e.Key;
        if (key == Key.Escape) { recording = false; ShowHotkey(); return; }
        var mods = Keyboard.Modifiers;
        if (key < Key.A || key > Key.Z ||
            (mods != ModifierKeys.Alt && mods != (ModifierKeys.Control | ModifierKeys.Alt))) return;
        recording = false;
        app.Change(app.Options with {
            Hotkey = (char)('A' + (int)key - (int)Key.A),
            UseControl = mods.HasFlag(ModifierKeys.Control)
        });
        ShowHotkey();
    }
}

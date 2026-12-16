using System;
using System.IO;
using System.Linq;
using System.Runtime.InteropServices;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using System.Windows.Controls;
using System.Diagnostics;
using Bloom;

internal static class Program
{
    static void Check(bool ok, string description)
    {
        if (!ok) throw new Exception(description);
        Console.WriteLine("OK  " + description);
    }

    [STAThread]
    static void Main(string[] args)
    {
        if (args is ["--drag-check"])
        {
            CheckDrag();
            return;
        }
        if (args is ["--motion-check"])
        {
            CheckMotion();
            return;
        }
        if (args is ["--wheel-check"])
        {
            CheckMenu();
            return;
        }
        if (args is ["--hover-check",var x,var y,var fixture])
        {
            using var worker = new HoverWorker();
            var location = new System.Drawing.Point(int.Parse(x),int.Parse(y));
            for(int i=0;i<4;i++)
            {
                var timer = Stopwatch.StartNew();
                var actual = worker.FindAsync(location, i==0 ? Console.WriteLine : null).GetAwaiter().GetResult();
                Console.WriteLine($"probe {i}: {timer.Elapsed.TotalMilliseconds:F1} ms");
                Check(string.Equals(actual,Path.GetFullPath(fixture),StringComparison.OrdinalIgnoreCase),
                    "hovered fixture");
            }
            return;
        }
        string work = Directory.CreateTempSubdirectory("Bloom-test-").FullName;
        try
        {
            var store = new PreferenceStore(work);
            Check(store.Load() == new Preferences(), "safe defaults");
            var p = new Preferences(145,Appearance.Dark,true,'F',true);
            store.Save(p);
            Check(store.Load() == p, "settings round trip");
            for (int i=75;i<=150;i+=5) _ = store.QueueSave(p with {Scale=i});
            store.Pending.GetAwaiter().GetResult();
            Check(store.Load().Scale == 150,"last change wins during rapid updates");
            TestHitNames(work);
            var startup = new StartupEntry(@"C:\My Apps\Bloom.exe");
            Check(startup.Command == "\"C:\\My Apps\\Bloom.exe\" --tray", "startup quotes and tray mode");
            Task.Run(() => TestFiles(work)).GetAwaiter().GetResult();
            Render(args.FirstOrDefault());
            Task.Run(() => TestAudio(work)).GetAwaiter().GetResult();
        }
        finally { Directory.Delete(work,true); }
    }

    [DllImport("user32.dll")]
    private static extern nint WindowFromPoint(System.Drawing.Point point);

    static void CheckMotion()
    {
        var app = new App(startShell:false);
        app.InitializeComponent();
        Palette.Apply(Appearance.Dark);
        SettingsWindow window = null!;
        bool animated = SystemParameters.ClientAreaAnimation && SystemParameters.MinimizeAnimation;
        int frames = 0;
        void Sample(object? sender, EventArgs e)
        {
            if (window.Floats.Opacity is > 0 and < 1 && window.FrameScale.ScaleX is > 0 and < 1)
                frames++;
        }
        bool Ready() => window.IsVisible && window.WindowState == WindowState.Normal &&
            window.Floats.Opacity == 1 && window.FrameScale.ScaleX == 1 && window.Floats.CacheMode == null;
        bool HitsWindow(FrameworkElement element, double x, double y)
        {
            var p = element.PointToScreen(new Point(x,y));
            var hwnd = new System.Windows.Interop.WindowInteropHelper(window).Handle;
            return WindowFromPoint(new System.Drawing.Point((int)p.X, (int)p.Y)) == hwnd;
        }
        async Task Exercise()
        {
            using var shell = new WindowsShell(_ => { });
            Check(shell.Handle != 0 && app.Windows.Count == 0, "shortcut host does not create settings");
            app.ShowSettings();
            window = (SettingsWindow)app.MainWindow!;
            window.IsEnabled = false;
            CompositionTarget.Rendering += Sample;
            await Task.Delay(650);
            Check(Ready(), "settings shown");
            window.IsEnabled = true;
            var first = (FrameworkElement)window.Cards.Children[0];
            Check(HitsWindow(window.Floats,190,40) && HitsWindow(first,100,30) &&
                !HitsWindow(window.Floats,190,91) && !HitsWindow(first,100,first.ActualHeight+6) &&
                !HitsWindow(first,first.ActualWidth+8,40), "Windows hit test passes through panel gaps only");
            window.IsEnabled = false;
            frames = 0;
            SystemCommands.MinimizeWindow(window);
            await Task.Delay(550);
            Check(window.WindowState == WindowState.Minimized && (!animated || frames > 0),
                $"minimize by system command ({frames} intermediate frames)");
            frames = 0;
            window.WindowState = WindowState.Normal;
            await Task.Delay(550);
            Check(Ready() && (!animated || frames > 0), $"restore ({frames} intermediate frames)");
            var origin = window.PointToScreen(default);
            var old = new WeakReference(window);
            window.Close();
            await Task.Delay(420);
            Check(!window.IsVisible && app.Windows.Count == 0 && app.MainWindow == null &&
                shell.Handle != 0, "release the settings HWND while retaining the shortcut host");
            app.ShowSettings();
            window = (SettingsWindow)app.MainWindow!;
            window.IsEnabled = false;
            await Task.Delay(420);
            Check(Ready() && (origin - window.PointToScreen(default)).Length < 2,
                "reopen from tray at the same position");
            GC.Collect();
            GC.WaitForPendingFinalizers();
            GC.Collect();
            Check(!old.IsAlive, "previous window is collectible");
            window.Close();
            await Task.Delay(60);
            app.ShowSettings();
            window = (SettingsWindow)app.MainWindow!;
            await Task.Delay(420);
            Check(Ready(), "reopen during hide");
            CompositionTarget.Rendering -= Sample;
        }
        var run = app.Dispatcher.InvokeAsync(Exercise).Task.Unwrap();
        _ = run.ContinueWith(_ => app.Dispatcher.InvokeAsync(() => app.Shutdown()));
        app.Run();
        run.GetAwaiter().GetResult();
    }

    // Drag the title bar once. Observe the actual HWND, including the final
    // mouse-up position. No synthetic mouse input or user settings writes.
    static void CheckDrag()
    {
        var app = new App(startShell:false);
        app.InitializeComponent();
        Palette.Apply(Appearance.Dark);
        var window = new SettingsWindow(app) { Title = "Bloom · Drag test" };
        var moves = new System.Collections.Generic.List<Point>();
        var dragTime = new Stopwatch();
        int samples = 0;
        window.Header.PreviewMouseMove += (_, _) => {
            if (window.Header.IsMouseCaptured) samples++;
        };
        Point start = default, grab = default;
        bool success = false;
        window.Header.PreviewMouseLeftButtonDown += (_, e) => {
            moves.Clear();
            start = window.PointToScreen(default);
            grab = e.GetPosition(window);
            dragTime.Restart();
        };
        window.LocationChanged += (_, _) => {
            if (start != default) moves.Add(window.PointToScreen(default));
        };
        window.Header.PreviewMouseLeftButtonUp += (_, e) => {
            dragTime.Stop();
            var expected = window.PointToScreen(e.GetPosition(window)) - (window.PointToScreen(grab) - window.PointToScreen(default));
            window.Dispatcher.InvokeAsync(async () => {
                await Task.Delay(150);
                var end = window.PointToScreen(default);
                var offset = end - start;
                var error = (end - expected).Length;
                Console.WriteLine($"drag delta={offset}; samples={samples}; elapsed={dragTime.Elapsed.TotalMilliseconds:F2}ms; positions={moves.Count}; release error={error:F2}px");
                Console.WriteLine(string.Join(", ",moves));
                success = offset.Length > 10 && (moves.Count >= 2 || !SystemParameters.ClientAreaAnimation) && error < 2 &&
                    !window.Header.IsMouseCaptured;
                app.Shutdown();
            });
        };
        var timeout = new System.Windows.Threading.DispatcherTimer { Interval = TimeSpan.FromSeconds(90) };
        timeout.Tick += (_,_) => app.Shutdown();
        timeout.Start();
        window.Present();
        app.Run();
        timeout.Stop();
        Check(success, "header movement and capture release");
    }

    // Interactive smoke test for the actual overlay, with an isolated PNG and
    // an explicit taskbar window so it can be activated without Explorer.
    static void CheckMenu()
    {
        var app = new App(startShell:false);
        app.InitializeComponent();
        Palette.Apply(Appearance.Light);
        string work = Directory.CreateTempSubdirectory("Bloom-wheel-").FullName;
        try
        {
            var file = Path.Combine(work,"test.png");
            using (var stream = File.Create(file))
            {
                var encoder = new PngBitmapEncoder();
                encoder.Frames.Add(BitmapFrame.Create(BitmapSource.Create(36,24,96,96,PixelFormats.Bgra32,null,new byte[36*24*4],36*4)));
                encoder.Save(stream);
            }
            var menu = new Overlay(file,new Preferences(100,Appearance.Light),false,Console.WriteLine) {
                Title = "Bloom · PNG to JPG test", ShowInTaskbar = true
            };
            menu.Closed += (_,_) => app.Shutdown();
            var timeout = new System.Windows.Threading.DispatcherTimer { Interval = TimeSpan.FromSeconds(90) };
            timeout.Tick += (_,_) => menu.Close();
            timeout.Start();
            menu.Open(new System.Drawing.Point(600,420));
            app.Run();
            timeout.Stop();
            Check(File.Exists(file) && new FileInfo(Path.ChangeExtension(file,"jpg")) is { Exists:true, Length:>0 },
                  "wheel click to JPG");
        }
        finally { Directory.Delete(work,true); }
    }

    static void TestHitNames(string dir)
    {
        string folder = Directory.CreateDirectory(Path.Combine(dir,"folder")).FullName;
        var image = Path.Combine(folder,"Мой кадр.2.jpg");
        File.WriteAllText(image,"a");
        File.WriteAllText(Path.Combine(folder,"selected.png"),"b");
        Check(HoverFile.Resolve(folder,"Мой кадр.2.jpg",false)==image,"hovered name, independent of selection");
        Check(HoverFile.Resolve(folder,"Мой кадр.2",true)==image,"hidden extension with dots in stem");
        File.WriteAllText(Path.Combine(folder,"Мой кадр.2.png"),"c");
        Check(HoverFile.Resolve(folder,"Мой кадр.2",true)==null,"ambiguous item rejected");
        Directory.CreateDirectory(Path.Combine(folder,"Album"));
        Check(HoverFile.Resolve(folder,"Album",true)==null && HoverFile.Resolve(folder,"",true)==null &&
            HoverFile.Resolve(folder,"../selected.png",true)==null && HoverFile.Resolve(folder,"missing",false)==null,
            "folders, empty area, non-local names and missing files ignored");
    }

    static void TestFiles(string dir)
    {
        string picture = Path.Combine(dir,"Тест фото.png");
        using (var stream = File.Create(picture))
        {
            var encoder = new PngBitmapEncoder();
            encoder.Frames.Add(BitmapFrame.Create(BitmapSource.Create(36,24,96,96,PixelFormats.Bgra32,null,new byte[36*24*4],36*4)));
            encoder.Save(stream);
        }
        var original = File.ReadAllBytes(picture);
        Check(Conversion.Preview(picture)?.PixelWidth==100,"bounded thumbnail");
        string occupied = Path.ChangeExtension(picture,"jpg");
        File.WriteAllText(occupied,"prior");
        var copy = Conversion.Run(picture,"JPG",1,false,_ => {});
        Check(File.Exists(copy.Path) && copy.Path.EndsWith(" (2).jpg") && File.ReadAllText(occupied)=="prior"
              && File.ReadAllBytes(picture).SequenceEqual(original), "copy, Unicode paths, existing target");
        foreach (var target in Conversion.Targets(copy.Path))
        {
            var result = Conversion.Run(copy.Path,target,1,false,_=>{});
            using var input = File.OpenRead(result.Path);
            var image = BitmapDecoder.Create(input,BitmapCreateOptions.None,BitmapCacheOption.OnLoad).Frames[0];
            Check(target == "ICO" ? image.PixelWidth==256 && image.PixelHeight==256 :
                image.PixelWidth == 36 && image.PixelHeight == 24, "JPG to " + target);
        }
        foreach (var compression in new[] { 0, 2 })
        {
            var result = Conversion.Run(copy.Path,"PNG",compression,false,_=>{});
            using var file = File.OpenRead(result.Path);
            var png = new PngBitmapDecoder(file,BitmapCreateOptions.None,BitmapCacheOption.OnLoad);
            Check(png.Frames[0].PixelWidth==36,"PNG compression preset " + compression);
        }
        var denied = Conversion.Run(picture,"BMP",1,true,_=>{},_=>throw new UnauthorizedAccessException());
        Check(denied.Warning!=null && File.Exists(denied.Path) && File.Exists(picture), "recycle failure keeps both");
        string trash = Path.Combine(dir,"mock-trash");
        var replaced = Conversion.Run(picture,"JPG",2,true,_=>{},file=>File.Move(file,trash));
        Check(replaced.Warning == null && !File.Exists(picture) && File.ReadAllBytes(trash).SequenceEqual(original)
              && File.Exists(replaced.Path), "replace after verified encode");
        File.WriteAllText(picture,"broken input");
        bool failed = false;
        try { Conversion.Run(picture,"JPG",0,true,_=>{},_=>File.WriteAllText(picture,"unexpected")); }
        catch { failed = true; }
        Check(failed && File.ReadAllText(picture)=="broken input" && !Directory.EnumerateFiles(dir,".bloom-*").Any(),
              "invalid source kept, no temp files left");
    }

    static void TestAudio(string dir)
    {
        var wav = Path.Combine(dir,"tone.wav");
        const int rate = 44100;
        using (var w = new BinaryWriter(File.Create(wav)))
        {
            w.Write("RIFF"u8); w.Write(36+rate*2); w.Write("WAVEfmt "u8); w.Write(16); w.Write((short)1);
            w.Write((short)1); w.Write(rate); w.Write(rate*2); w.Write((short)2); w.Write((short)16);
            w.Write("data"u8); w.Write(rate*2);
            for (int i=0;i<rate;i++) w.Write((short)(12000*Math.Sin(440*2*Math.PI*i/rate)));
        }
        for (int preset=0;preset<3;preset++)
        {
            var audio = Conversion.Run(wav,"MP3",preset,preset==2,_=>{},path=>File.Move(path,path+".recycled"));
            var bytes = new FileInfo(audio.Path).Length;
            Check(bytes > 10000 && File.Exists(preset==2 ? wav+".recycled" : wav), "WAV to MP3, bytes = "+bytes);
        }
    }

    static void Render(string? output)
    {
        var app = new App(startShell:false);
        app.InitializeComponent();
        Palette.Apply(Appearance.Light);
        var window = new SettingsWindow(app);
        var panel = (FrameworkElement)window.Content;
        window.Tip.Text = "Наведите курсор на файл и удерживайте Alt + Q.";
        var flower = window.Demo;
        foreach (var theme in new[] { Appearance.Light, Appearance.Dark })
        {
            Palette.Apply(theme);
            window.SystemMode.IsChecked=false;
            window.LightMode.IsChecked=theme==Appearance.Light;
            window.DarkMode.IsChecked=theme==Appearance.Dark;
            var petal = (Border)flower.Children[0];
            var shape = (System.Windows.Shapes.Path)((Grid)petal.Child).Children[0];
            var gradient = (LinearGradientBrush)shape.Fill;
            Check((gradient.GradientStops[2].Color.R > 140)==(theme==Appearance.Dark),"live contrast on "+theme);
            window.Demo.ShowStatus(68,"JPG → PNG");
            window.Demo.ShowStatus(100,"demo.png");
            window.Demo.ShowMenu("demo.jpg",true);
            panel.Measure(new Size(956,706));
            panel.Arrange(new Rect(0,0,956,706));
            panel.UpdateLayout();
            var img = new RenderTargetBitmap(956,706,96,96,PixelFormats.Pbgra32);
            img.Render(panel);
            var pixels = new byte[956 * 706 * 4];
            img.CopyPixels(pixels, 956 * 4, 0);
            byte Alpha(int x, int y) => pixels[4 * (y * 956 + x) + 3];
            Check(window.AllowsTransparency && ((SolidColorBrush)window.Background).Color.A == 0 &&
                  Alpha(5,5) == 0 && Alpha(400,91) == 0 && Alpha(450,200) == 0 &&
                  Alpha(500,680) == 0 && Alpha(200,45) > 225 && Alpha(120,130) > 225,
                  theme + " floating panels, transparent edges and gaps");
            foreach (FrameworkElement card in window.Cards.Children.Cast<FrameworkElement>().SkipLast(1))
            {
                var middle = card.TranslatePoint(new Point(120,card.ActualHeight + 6),panel);
                Check(Alpha((int)middle.X,(int)middle.Y) == 0, theme + " clear gap after row " + Grid.GetRow(card));
            }
            if (output != null)
            {
                Directory.CreateDirectory(output);
                using var f = File.Create(Path.Combine(output,theme+".png"));
                var encoder = new PngBitmapEncoder();
                encoder.Frames.Add(BitmapFrame.Create(img));
                encoder.Save(f);
            }
            Check(window.Demo.ActualWidth==210, theme + " settings and preview");
            window.ScaleSlider.Value=150;
            panel.UpdateLayout();
            Check(window.Demo.RenderTransform.Value.M11 == 1.5 && window.Demo.ActualWidth==210,
                "150% render transform, no layout growth");
            window.ScaleSlider.Value=100;
        }
        var watch = Stopwatch.StartNew();
        for (int i=0;i<1000;i++)
        {
            window.ScaleSlider.Value=75 + i%16 * 5;
            panel.UpdateLayout();
        }
        Console.WriteLine($"1000 slider changes + layout (no GPU): {watch.Elapsed.TotalMilliseconds:F0} ms");
        window.ScaleSlider.Value=100;
    }
}

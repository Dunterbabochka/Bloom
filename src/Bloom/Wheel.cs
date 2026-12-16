using System;
using System.Collections.Generic;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Media.Animation;
using System.Windows.Media.Effects;
using System.Windows.Shapes;
using System.Windows.Threading;
using Path = System.Windows.Shapes.Path;

namespace Bloom;

// The same 210-DIP canvas is hosted by the live preview and the desktop overlay.
internal sealed class Wheel : Canvas
{
    private readonly DispatcherTimer delay = new() { Interval = TimeSpan.FromMilliseconds(350) };
    private readonly DispatcherTimer leave = new() { Interval = TimeSpan.FromMilliseconds(300) };
    private readonly List<Border> options = [];
    private readonly Ellipse thumbnail = new() { Width = 48, Height = 48, Stroke = Brushes.White, StrokeThickness = 1.5 };
    private readonly Border center = new() { Width = 48, Height = 48, CornerRadius = new(24), ClipToBounds = true };
    private readonly Grid status = new() { Width = 48, Height = 48 };
    private readonly TextBlock percent = Label("", 12);
    private readonly Path arc = new() { StrokeThickness = 4, StrokeStartLineCap = PenLineCap.Round, StrokeEndLineCap = PenLineCap.Round };
    private TextBlock caption = Label("", 11);
    private Border? selected;
    private bool compact;
    private bool preview;
    private string? target;
    private int preset = 1;
    public Action<string, int>? Confirm;
    public Action? Cancel;
    public bool HasTarget => target != null;
    private readonly ScaleTransform zoom = new();
    public double Zoom { set { zoom.ScaleX = value; zoom.ScaleY = value; } }

    private static T Frozen<T>(T value) where T : Freezable { value.Freeze(); return value; }
    private static readonly Geometry Petal = Frozen(Geometry.Parse(
        "M1 40 Q1 30 14 23 L48 5 C69 -6 83 11 83 40 C83 69 69 86 48 75 L14 57 Q1 50 1 40 Z"));
    private static readonly Geometry Photo = Frozen(Geometry.Parse(
        "M4 1 H13 L19 7 V21 H4 Z M13 1 V7 H19 M7 17 L10 13 12 15 14 13 16 17 Z M9 9 H9.5"));
    private static readonly Geometry Audio = Frozen(Geometry.Parse("M3 9 V13 M7 4 V18 M11 1 V21 M15 5 V17 M19 8 V14"));
    private static readonly Geometry Tick = Frozen(Geometry.Parse("M13 24 L21 32 35 16"));
    private static readonly DropShadowEffect Shadow = Frozen(new DropShadowEffect {
        BlurRadius = 7, ShadowDepth = 1, Color = Colors.MidnightBlue, Opacity = .3 });
    private static readonly DropShadowEffect Glow = Frozen(new DropShadowEffect {
        BlurRadius = 13, ShadowDepth = 1, Color = Colors.DodgerBlue, Opacity = .8 });
    private static SolidColorBrush Brush(string hex) => Frozen(new SolidColorBrush((Color)ColorConverter.ConvertFromString(hex)));
    private static TextBlock Label(string text, double size) => new() {
        Text = text, FontFamily = new("Segoe UI"), FontSize = size, FontWeight = FontWeights.Bold,
        HorizontalAlignment = HorizontalAlignment.Center,
        VerticalAlignment = VerticalAlignment.Center, TextAlignment = TextAlignment.Center, IsHitTestVisible = false
    };

    public Wheel()
    {
        Width = Height = 210;
        RenderTransformOrigin = new Point(.5,.5);
        RenderTransform = zoom;
        percent.SetResourceReference(TextBlock.ForegroundProperty,"PetalText");
        ClipToBounds = false;
        delay.Tick += (_, _) => { delay.Stop(); ShowOptions(); };
        leave.Tick += (_, _) => ResetHover();
        Unloaded += (_, _) => ResetHover();
        center.MouseEnter += (_, _) => ResetHover();
        center.MouseLeftButtonUp += (_, _) => Cancel?.Invoke();
        ToolTipService.SetIsEnabled(this, false);
    }

    private void Place(FrameworkElement element, double x, double y)
    {
        SetLeft(element, x);
        SetTop(element, y);
        Children.Add(element);
    }

    public void ShowMenu(string path, bool demo = false)
    {
        ResetHover();
        Children.Clear();
        preview = demo;
        var targets = Conversion.Targets(path);
        string source = Conversion.TypeOf(path);
        for (int i = 0; i < targets.Length; i++)
        {
            double angle = targets.Length == 1 ? -90 : -60 + i * 360.0 / targets.Length;
            AddPetal(targets[i], angle, targets.Length);
        }
        thumbnail.Fill = new LinearGradientBrush(Color.FromRgb(65,99,246), Color.FromRgb(109,44,174), 75);
        var icon = Label(source == "WAV" ? "♫" : "▧", 16);
        icon.Foreground = Brushes.White;
        icon.Margin = new(0,0,0,13);
        var type = Label(source, 10);
        type.Foreground = Brushes.White;
        var chip = new Border { Background = Brush("#CA0C1640"), CornerRadius = new(6), Padding = new(4,0,4,0),
            HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Bottom, Margin = new(0,0,0,5), Child = type };
        if (center.Child is Grid oldBody) oldBody.Children.Clear();
        var body = new Grid();
        body.Children.Add(thumbnail);
        body.Children.Add(icon);
        body.Children.Add(chip);
        center.Child = body;
        Place(center,81,81);
        if (demo)
        {
            var drawing = new DrawingGroup();
            using (var dc = drawing.Open())
            {
                dc.DrawRectangle(new LinearGradientBrush(Color.FromRgb(101,86,176), Colors.Orange, 90), null, new Rect(0,0,48,35));
                dc.DrawEllipse(Brushes.LightYellow, null, new Point(35,21), 5, 5);
                dc.DrawGeometry(Brush("#252345"), null, Geometry.Parse("M0 26 L10 19 14 21 21 11 34 27 48 21 48 48 0 48Z"));
            }
            SetThumbnail(new DrawingImage(drawing));
        }
        if (SystemParameters.ClientAreaAnimation)
            BeginAnimation(OpacityProperty, new DoubleAnimation(0,1,TimeSpan.FromMilliseconds(170)));
    }

    public void SetThumbnail(ImageSource image)
    {
        thumbnail.Fill = new ImageBrush(image) { Stretch = Stretch.UniformToFill };
        if (center.Child is Grid g) g.Children[1].Visibility = Visibility.Hidden;
    }

    private void AddPetal(string name, double angle, int count)
    {
        var face = new Path {
            Data = Petal, Width = 84, Height = 80, StrokeThickness = 1.5,
            RenderTransformOrigin = new Point(.5,.5), Effect = Shadow
        };
        var rotate = new TransformGroup();
        rotate.Children.Add(new ScaleTransform(1, count is 4 or 5 ? 1.15 : 1));
        rotate.Children.Add(new RotateTransform(angle));
        face.RenderTransform = rotate;
        var icon = new Path {
            Data = name == "MP3" ? Audio : Photo,
            StrokeThickness = 1.85, StrokeLineJoin = PenLineJoin.Round,
            StrokeStartLineCap = PenLineCap.Round, StrokeEndLineCap = PenLineCap.Round,
            Width = 22, Height = 22, HorizontalAlignment = HorizontalAlignment.Center
        };
        var label = Label(name,13);
        var stack = new StackPanel { VerticalAlignment = VerticalAlignment.Center, IsHitTestVisible = false };
        stack.Children.Add(icon);
        stack.Children.Add(label);
        var grid = new Grid();
        grid.Children.Add(face);
        grid.Children.Add(stack);
        double x = Math.Cos(angle * Math.PI / 180), y = Math.Sin(angle * Math.PI / 180);
        var scale = new ScaleTransform();
        var shift = new TranslateTransform();
        var transforms = new TransformGroup();
        transforms.Children.Add(scale);
        transforms.Children.Add(shift);
        var button = new Border { Width = 84, Height = 80, Child = grid, Cursor = Cursors.Hand,
            RenderTransformOrigin = new Point(.5,.5), RenderTransform = transforms };
        void IdleColors()
        {
            face.SetResourceReference(Shape.FillProperty,"Glass");
            face.SetResourceReference(Shape.StrokeProperty,"PetalEdge");
            icon.SetResourceReference(Shape.StrokeProperty,"PetalIcon");
            label.SetResourceReference(TextBlock.ForegroundProperty,"PetalText");
        }
        IdleColors();
        void Paint(bool on)
        {
            if (on)
            {
                face.SetResourceReference(Shape.FillProperty,"ActiveGlass");
                face.Stroke = Brushes.LightCyan;
                icon.Stroke = label.Foreground = Brushes.White;
            }
            else IdleColors();
            face.Effect = on ? Glow : Shadow;
            var duration = TimeSpan.FromMilliseconds(SystemParameters.ClientAreaAnimation ? 120 : 0);
            scale.BeginAnimation(ScaleTransform.ScaleXProperty,new DoubleAnimation(on ? 1.12 : 1, duration));
            scale.BeginAnimation(ScaleTransform.ScaleYProperty,new DoubleAnimation(on ? 1.12 : 1, duration));
            shift.BeginAnimation(TranslateTransform.XProperty,new DoubleAnimation(on ? x*6 : 0, duration));
            shift.BeginAnimation(TranslateTransform.YProperty,new DoubleAnimation(on ? y*6 : 0, duration));
        }
        button.Tag = (Action<bool>)Paint;
        button.MouseEnter += (_, _) => {
            leave.Stop();
            if (selected == button) { Highlight(1); return; }
            ResetHover();
            selected = button;
            target = name;
            Paint(true);
            if (name is "PNG" or "JPG" or "MP3") delay.Start();
        };
        button.MouseLeave += (_, _) => {
            delay.Stop();
            if (options.Count != 0) leave.Start();
            else ResetHover();
        };
        button.MouseLeftButtonUp += (_, _) => Submit();
        Place(button, 63 + 63*x, 65 + 63*y);
    }

    private void ShowOptions()
    {
        string[] labels = target switch {
            "JPG" => ["70%", "85%", "100%"],
            "MP3" => ["128 кбит/с", "192 кбит/с", "320 кбит/с"],
            "PNG" => ["Быстро", "Баланс", "Сильное сжатие"],
            _ => []
        };
        if (labels.Length == 0) return;
        // A shared strip above the flower also fits narrow settings windows.
        compact = preview && zoom.ScaleX > 1.2;
        double width = compact ? 76 : 90;
        for (int i = 0; i < labels.Length; i++)
        {
            int index = i;
            var text = Label(labels[i], compact ? 10 : 11);
            text.TextWrapping = TextWrapping.Wrap;
            var option = new Border { Width = width, Height = 32, CornerRadius = new(16), Child = text,
                BorderThickness = new(1), BorderBrush = Brushes.White, Effect = Shadow, Cursor = Cursors.Hand };
            option.MouseEnter += (_, _) => { leave.Stop(); Highlight(index); };
            option.MouseLeave += (_, _) => leave.Start();
            option.MouseLeftButtonUp += (_, _) => Submit();
            options.Add(option);
            Place(option,105-width/2+(index-1)*(width+3), -34);
        }
        Highlight(1);
    }

    private void Highlight(int index)
    {
        preset = index;
        for (int i=0; i<options.Count; i++)
        {
            options[i].SetResourceReference(Border.BackgroundProperty,i==index ? "ActiveGlass" : "Glass");
            var label = (TextBlock)options[i].Child;
            if (i==index) label.Foreground = Brushes.White;
            else label.SetResourceReference(TextBlock.ForegroundProperty,"PetalText");
        }
    }

    private void ResetHover()
    {
        leave.Stop();
        delay.Stop();
        if (selected?.Tag is Action<bool> paint) paint(false);
        selected = null;
        target = null;
        preset = 1;
        foreach (var option in options) Children.Remove(option);
        options.Clear();
    }

    internal void Submit()
    {
        if (target != null && (selected?.IsMouseOver == true || options.Exists(b => b.IsMouseOver)))
            Confirm?.Invoke(target, preset);
        else Cancel?.Invoke();
    }

    public void ShowStatus(int value, string text)
    {
        ResetHover();
        bool done = value == 100;
        if (!Children.Contains(status))
        {
            Children.Clear();
            status.Children.Clear();
            var disk = new Ellipse { Effect = Shadow };
            disk.SetResourceReference(Shape.FillProperty,"Glass");
            disk.SetResourceReference(Shape.StrokeProperty,"PetalEdge");
            status.Children.Add(disk);
            status.Children.Add(arc);
            status.Children.Add(percent);
            Place(status,81,81);
            caption = Label("",11);
            caption.MaxWidth = 180;
            caption.TextTrimming = TextTrimming.CharacterEllipsis;
            var badge = new Border { Padding = new(9,4,9,4), CornerRadius = new(13),
                Effect = Shadow, Child = caption, HorizontalAlignment = HorizontalAlignment.Center };
            badge.SetResourceReference(Border.BackgroundProperty,"Glass");
            var box = new Grid { Width = 210 };
            box.Children.Add(badge);
            Place(box,0,137);
        }
        caption.Text = text;
        percent.Text = done ? "" : value+"%";
        arc.SetResourceReference(Shape.StrokeProperty,done ? "PetalSuccess" : "PetalProgress");
        arc.Data = done ? Tick : MakeArc(value);
        caption.SetResourceReference(TextBlock.ForegroundProperty,done ? "PetalSuccess" : "PetalText");
    }

    private static Geometry MakeArc(int value)
    {
        double angle = value * Math.PI / 50;
        var figure = new PathFigure { StartPoint = new(24,2) };
        figure.Segments.Add(new ArcSegment(new(24+22*Math.Sin(angle),24-22*Math.Cos(angle)),
            new Size(22,22),0,value>50,SweepDirection.Clockwise,true));
        return new PathGeometry([figure]);
    }
}

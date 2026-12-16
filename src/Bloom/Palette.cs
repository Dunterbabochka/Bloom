using System;
using System.Windows;
using System.Windows.Media;
using Microsoft.Win32;

namespace Bloom;

internal static class Palette
{
    internal static bool IsDark { get; private set; }

    internal static bool Apply(Appearance choice)
    {
        bool dark = choice == Appearance.Dark ||
            (choice == Appearance.System && !UseLightApps());
        if (IsDark == dark && Application.Current.Resources.Contains("Glass")) return false;
        IsDark = dark;
        Set("Ink", "#121D43", "#F5F7FF");
        Set("Muted", "#415578", "#C6D0EC");
        Set("Line", "#B6C7E9", "#51638E");
        Set("Soft", "#DCE7FC", "#293655");
        Set("Hover", "#C5D8FF", "#394D82");
        Set("Accent", "#1645D2", "#AAD1FF");
        Set("Track", "#A9BBDE", "#475676");
        Set("Grip", "#7288B7", "#839BD4");
        Set("Rail", "#CCDAF3", "#414E78");
        Set("Edge", "#FFFFFF", "#768FC9");
        Set("StageA", "#BBCFFF", "#1849AA");
        Set("StageB", "#EDF2FF", "#101936");
        Set("StageC", "#D1C9FF", "#382385");
        Set("Halo", "#988AFF", "#5944EA");
        Set("HaloFade", "#00988AFF", "#005944EA");
        // Contrast against Explorer: light petals on dark windows, graphite on light.
        Set("PetalText", "#FAFBFF", "#111A35");
        Set("PetalIcon", "#92CDFF", "#1748FB");
        Set("PetalEdge", "#768ABD", "#FAFCFF");
        Set("PetalSuccess", "#74F6BC", "#057451");
        Set("PetalProgress", "#7DC6FF", "#224DFF");
        Gradient("Glass", 66, dark
            ? ["#C1DAFF","#F8FDFF","#E2E4FF","#FFF0FB","#C8FCFF"]
            : ["#52668E","#253454","#151E3A","#283150","#454775"]);
        Gradient("ActiveGlass", 60, ["#55C8FF","#117AFF","#1542F1","#244DFF"]);
        Gradient("Surface", 72, dark ? ["#FC223152","#FA16203C","#FA111935"]
            : ["#FEFFFFFF","#F9F8FBFF","#F9ECF2FF"]);
        Gradient("Header", 28, dark ? ["#192B59","#101A33","#1C2855"]
            : ["#F8FBFF","#FFFFFF","#DEE9FF"]);
        Gradient("Rim", 62, dark ? ["#829AD8","#394E7E","#334373","#7388C4"]
            : ["#B6CAF2","#94ADDF","#879FD4","#B6C8F6"]);
        Gradient("Inset", 88, dark ? ["#A80C142F","#7A2B385B"] : ["#D8E5F8","#E9F1FF"]);
        Gradient("Selection", 85, dark ? ["#516FC7","#304991","#293B80"] : ["#FFFFFF","#FAFCFF"]);
        return true;
    }

    private static void Gradient(string key, double angle, string[] colors)
    {
        var brush = new LinearGradientBrush { StartPoint = new(0,0),
            EndPoint = new(Math.Cos(angle*Math.PI/180), Math.Sin(angle*Math.PI/180)) };
        var end = brush.EndPoint;
        brush.EndPoint = new(end.X*(end.X+end.Y),end.Y*(end.X+end.Y));
        for (int i=0; i<colors.Length; i++)
            brush.GradientStops.Add(new((Color)ColorConverter.ConvertFromString(colors[i]),
                i / (double)(colors.Length-1)));
        brush.Freeze();
        Application.Current.Resources[key] = brush;
    }

    private static void Set(string key, string light, string dark)
    {
        var color = (Color)ColorConverter.ConvertFromString(IsDark ? dark : light);
        Application.Current.Resources[key+"Color"] = color;
        var brush = new SolidColorBrush(color);
        brush.Freeze();
        Application.Current.Resources[key] = brush;
    }

    private static bool UseLightApps()
    {
        try {
            return Registry.GetValue(@"HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
                "AppsUseLightTheme", 1) is not 0;
        }
        catch (UnauthorizedAccessException) { return true; }
        catch (System.Security.SecurityException) { return true; }
    }
}

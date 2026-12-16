using System;
using System.IO;
using System.Text.Json;
using System.Text.Json.Serialization;
using System.Threading.Tasks;
using Microsoft.Win32;

namespace Bloom;

[JsonConverter(typeof(JsonStringEnumConverter<Appearance>))]
internal enum Appearance { System, Light, Dark }

internal sealed record Preferences(int Scale = 100, Appearance Theme = Appearance.System,
    bool ReplaceOriginal = false, char Hotkey = 'Q', bool UseControl = false);

internal sealed class PreferenceStore(string folder)
{
    internal static readonly string DefaultFolder = Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "BloomConverter");
    private readonly string file = Path.Combine(folder, "settings.json");
    private static readonly JsonSerializerOptions JsonOptions = new() { WriteIndented = true };
    private Task writes = Task.CompletedTask;

    public Preferences Load()
    {
        if (!File.Exists(file)) return new();
        var p = JsonSerializer.Deserialize<Preferences>(File.ReadAllText(file)) ?? new();
        return p with {
            Scale = Math.Clamp(p.Scale, 75, 150) / 5 * 5,
            Theme = Enum.IsDefined(p.Theme) ? p.Theme : Appearance.System,
            Hotkey = p.Hotkey is >= 'A' and <= 'Z' ? p.Hotkey : 'Q'
        };
    }

    public void Save(Preferences value)
    {
        Directory.CreateDirectory(folder);
        string temporary = file + ".tmp";
        File.WriteAllText(temporary, JsonSerializer.Serialize(value, JsonOptions));
        File.Move(temporary, file, true);
    }

    // Called on the dispatcher. Serialize writes in input order without blocking rendering.
    public Task QueueSave(Preferences value) => writes = writes.ContinueWith(_ => Save(value),
        TaskScheduler.Default);

    public Task Pending => writes;
}

internal sealed class StartupEntry(string executable)
{
    private const string Key = @"Software\Microsoft\Windows\CurrentVersion\Run";
    private const string Name = "BloomConverter";
    internal string Command => $"\"{executable}\" --tray";

    public bool Enabled
    {
        get
        {
            using var key = Registry.CurrentUser.OpenSubKey(Key);
            return string.Equals(key?.GetValue(Name) as string, Command, StringComparison.OrdinalIgnoreCase);
        }
        set
        {
            using var key = Registry.CurrentUser.CreateSubKey(Key);
            if (value) key.SetValue(Name, Command, RegistryValueKind.String);
            else key.DeleteValue(Name, false);
        }
    }
}

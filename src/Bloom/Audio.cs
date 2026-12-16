using System;
using System.IO;
using System.Threading.Tasks;
using Windows.Media.MediaProperties;
using Windows.Media.Transcoding;
using Windows.Storage;

namespace Bloom;

internal static class Audio
{
    internal static void Encode(string source, string destination, int preset, Action<int> progress)
        => EncodeAsync(source, destination, preset, progress).GetAwaiter().GetResult();

    private static async Task EncodeAsync(string source, string destination, int preset, Action<int> progress)
    {
        var profile = MediaEncodingProfile.CreateMp3(AudioEncodingQuality.High);
        profile.Audio.Bitrate = new uint[] { 128000, 192000, 320000 }[preset];
        using (var read = File.OpenRead(source))
        using (var write = File.Open(destination, FileMode.CreateNew, FileAccess.ReadWrite, FileShare.None))
        using (var inputStream = read.AsRandomAccessStream())
        using (var outputStream = write.AsRandomAccessStream())
        {
            var job = await new MediaTranscoder().PrepareStreamTranscodeAsync(inputStream, outputStream, profile);
            if (!job.CanTranscode)
                throw new NotSupportedException("Windows не удалось открыть WAV или выбрать кодек MP3.");
            await job.TranscodeAsync().AsTask(default(System.Threading.CancellationToken), new ProgressRelay(progress));
            write.Flush(true);
        }
        var output = await StorageFile.GetFileFromPathAsync(destination);
        var properties = await output.Properties.GetMusicPropertiesAsync();
        if (properties.Duration <= TimeSpan.Zero || (await output.GetBasicPropertiesAsync()).Size == 0)
            throw new InvalidDataException("Windows не удалось проверить готовый MP3.");
    }

    private sealed class ProgressRelay(Action<int> progress) : IProgress<double>
    {
        private int last = 5;
        public void Report(double percent)
        {
            int value = Math.Clamp((int)percent, 5, 98);
            if (value > last) progress(last = value);
        }
    }
}

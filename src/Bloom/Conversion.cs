using System;
using System.IO;
using System.Linq;
using System.Security.Cryptography;
using System.Windows;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using Microsoft.VisualBasic.FileIO;

namespace Bloom;

internal record Result(string Path, string? Warning = null);

internal static class Conversion
{
    internal static readonly string[] Images = ["PNG", "JPG", "GIF", "JXR", "BMP", "ICO", "TIFF"];
    internal static string TypeOf(string path) => Path.GetExtension(path).ToUpperInvariant() switch
    {
        ".JPEG" => "JPG", ".TIF" => "TIFF", var ext => ext.TrimStart('.')
    };

    internal static string[] Targets(string path)
    {
        var ext = TypeOf(path);
        if (ext == "WAV") return ["MP3"];
        if (!Images.Contains(ext)) throw new NotSupportedException("Выберите JPG, PNG, BMP, TIFF, JXR, GIF, ICO или WAV.");
        return Images.Where(t => t != ext).ToArray();
    }

    internal static BitmapSource? Preview(string path)
    {
        if (TypeOf(path) == "WAV") return null;
        using var stream = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.Read | FileShare.Delete);
        var frame = BitmapDecoder.Create(stream,BitmapCreateOptions.DelayCreation,BitmapCacheOption.None).Frames[0];
        if ((long)frame.PixelWidth * frame.PixelHeight > 80_000_000) return null;
        bool portrait = frame.PixelHeight > frame.PixelWidth;
        stream.Position = 0;
        var image = new BitmapImage();
        image.BeginInit();
        image.CacheOption = BitmapCacheOption.OnLoad;
        image.StreamSource = stream;
        if (portrait) image.DecodePixelHeight = 100;
        else image.DecodePixelWidth = 100;
        image.EndInit();
        image.Freeze();
        return image;
    }

    // Only the file we created can become a result. An occupied name is never overwritten.
    internal static Result Run(string source, string format, int preset, bool replace,
        Action<int> progress, Action<string>? recycle = null)
    {
        if (!Targets(source).Contains(format) || preset is < 0 or > 2)
            throw new ArgumentException("Неверный формат или параметры.");
        string directory = Path.GetDirectoryName(Path.GetFullPath(source))!;
        string stem = Path.GetFileNameWithoutExtension(source);
        string extension = "." + format.ToLowerInvariant();
        string temp = Path.Combine(directory, $".bloom-{Guid.NewGuid():N}.tmp{extension}");
        byte[]? original = null;
        string destination;
        using (var input = File.Open(source, FileMode.Open, FileAccess.Read, FileShare.Read))
        {
            if (replace)
            {
                original = SHA256.HashData(input);
                input.Position = 0;
            }
            progress(5);
            try
            {
                if (format == "MP3")
                    Audio.Encode(source, temp, preset, progress);
                else
                    EncodeImage(input, temp, format, preset, progress);

                string suffix = "";
                for (int i = 2; ; i++)
                {
                    destination = Path.Combine(directory, stem + suffix + extension);
                    try { File.Move(temp, destination, false); break; }
                    catch (IOException) when (File.Exists(destination) || Directory.Exists(destination))
                    {
                        suffix = $" ({i})";
                    }
                }
            }
            finally
            {
                if (File.Exists(temp)) File.Delete(temp);
            }
        }

        string? warning = null;
        if (replace)
        {
            try
            {
                var info = new FileInfo(source);
                if (info.Attributes.HasFlag(FileAttributes.ReparsePoint) ||
                    new DriveInfo(info.Directory!.Root.FullName).DriveType != DriveType.Fixed)
                    throw new IOException("Для этого расположения замена отключена.");
                // The input is unlocked for the shell. Do not remove a changed file.
                using (var current = File.OpenRead(source))
                    if (!SHA256.HashData(current).AsSpan().SequenceEqual(original))
                        throw new IOException("Исходный файл изменился.");
                using var output = File.OpenRead(destination);
                (recycle ?? Recycle)(source);
            }
            catch (Exception ex)
            {
                warning = "Результат сохранён. Не удалось переместить оригинал в корзину. " + ex.Message;
            }
        }
        progress(100);
        return new(destination, warning);
    }

    private static void Recycle(string source) => FileSystem.DeleteFile(source,
        UIOption.OnlyErrorDialogs, RecycleOption.SendToRecycleBin, UICancelOption.ThrowException);

    private static void EncodeImage(Stream input, string temp, string format, int preset, Action<int> progress)
    {
        var decoder = BitmapDecoder.Create(input, BitmapCreateOptions.PreservePixelFormat, BitmapCacheOption.None);
        if (decoder.Frames.Count != 1)
            throw new NotSupportedException("Поддерживаются только одностраничные изображения.");
        var frame = decoder.Frames[0];
        if ((long)frame.PixelWidth * frame.PixelHeight > 80_000_000)
            throw new NotSupportedException("Размер изображения превышает 80 мегапикселей.");
        BitmapSource bitmap = frame;
        if (frame.Metadata is BitmapMetadata meta)
        {
            string tag = decoder is JpegBitmapDecoder ? "/app1/ifd/{ushort=274}" : "/ifd/{ushort=274}";
            if (decoder is JpegBitmapDecoder or TiffBitmapDecoder && meta.GetQuery(tag) is ushort orientation)
            {
                var rotation = orientation switch { 3 or 4 => 180, 5 or 6 => 90, 7 or 8 => 270, _ => 0 };
                if (rotation != 0) bitmap = new TransformedBitmap(bitmap, new RotateTransform(rotation));
                if (orientation is 2 or 4 or 5 or 7)
                    bitmap = new TransformedBitmap(bitmap, new ScaleTransform(-1, 1));
            }
        }
        progress(25);
        if (format is "JPG" or "BMP")
        {
            // These outputs are opaque. Flatten transparent areas onto white.
            var bounds = new Rect(0, 0, bitmap.PixelWidth, bitmap.PixelHeight);
            var visual = new DrawingVisual();
            using (var dc = visual.RenderOpen())
            {
                dc.DrawRectangle(Brushes.White, null, bounds);
                dc.DrawImage(bitmap, bounds);
            }
            var flat = new RenderTargetBitmap(bitmap.PixelWidth, bitmap.PixelHeight, 96, 96, PixelFormats.Pbgra32);
            flat.Render(visual);
            bitmap = new FormatConvertedBitmap(flat, PixelFormats.Bgr24, null, 0);
        }
        if (format == "ICO")
        {
            const int size = 256;
            double scale = (double)size / Math.Max(bitmap.PixelWidth,bitmap.PixelHeight);
            double width = bitmap.PixelWidth * scale, height = bitmap.PixelHeight * scale;
            var visual = new DrawingVisual();
            using (var dc = visual.RenderOpen())
                dc.DrawImage(bitmap, new Rect((size-width)/2,(size-height)/2,width,height));
            var square = new RenderTargetBitmap(size,size,96,96,PixelFormats.Pbgra32);
            square.Render(visual);
            bitmap = new FormatConvertedBitmap(square,PixelFormats.Bgra32,null,0);
        }
        BitmapEncoder encoder = format switch
        {
            "JPG" => new JpegBitmapEncoder { QualityLevel = new[] {70, 85, 100}[preset] },
            "PNG" or "ICO" => new PngBitmapEncoder(),
            "GIF" => new GifBitmapEncoder(),
            "JXR" => new WmpBitmapEncoder { Lossless = true },
            "BMP" => new BmpBitmapEncoder(),
            "TIFF" => new TiffBitmapEncoder(),
            _ => throw new NotSupportedException()
        };
        encoder.Frames.Add(BitmapFrame.Create(bitmap, null, null, null));
        progress(50);
        using (var output = new FileStream(temp, FileMode.CreateNew, FileAccess.Write, FileShare.None))
        {
            if (format == "ICO")
            {
                using var png = new MemoryStream();
                encoder.Save(png);
                using var writer = new BinaryWriter(output, System.Text.Encoding.UTF8, true);
                // ICONDIR followed by one ICONDIRENTRY. Zero denotes a 256px dimension.
                writer.Write((ushort)0); writer.Write((ushort)1); writer.Write((ushort)1);
                writer.Write((byte)bitmap.PixelWidth); writer.Write((byte)bitmap.PixelHeight);
                writer.Write((ushort)0); writer.Write((ushort)1); writer.Write((ushort)32);
                writer.Write((int)png.Length); writer.Write(22);
                png.WriteTo(output);
            }
            else if (format == "PNG") PngModes.Save(encoder, output, preset);
            else encoder.Save(output);
            output.Flush(true);
        }
        progress(90);
        using var check = File.OpenRead(temp);
        var saved = BitmapDecoder.Create(check, BitmapCreateOptions.None, BitmapCacheOption.OnLoad).Frames[0];
        if (saved.PixelWidth != bitmap.PixelWidth || saved.PixelHeight != bitmap.PixelHeight)
            throw new InvalidDataException("Проверка результата не пройдена.");
    }
}

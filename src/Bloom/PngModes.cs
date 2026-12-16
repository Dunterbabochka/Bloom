using System;
using System.Buffers.Binary;
using System.IO;
using System.IO.Compression;
using System.Windows.Media.Imaging;

namespace Bloom;

// Recompress only the filtered pixel stream. WIC still handles colour types,
// palettes and transparency. The default preset uses WIC directly.
internal static class PngModes
{
    internal static void Save(BitmapEncoder encoder, Stream output, int preset)
    {
        if (preset == 1) { encoder.Save(output); return; }
        using var encoded = new MemoryStream();
        encoder.Save(encoded);
        var bytes = encoded.GetBuffer();
        int start = 8; // skip PNG signature
        int Next(int offset) => checked(offset + 12 + BinaryPrimitives.ReadInt32BigEndian(bytes.AsSpan(offset)));
        bool Data(int offset) => bytes.AsSpan(offset + 4, 4).SequenceEqual("IDAT"u8);
        while (!Data(start)) start = Next(start);
        output.Write(bytes, 0, start);

        // Compact consecutive IDAT chunks in place, removing length, type and CRC.
        int end = start, length = 0;
        while (Data(end))
        {
            int next = Next(end);
            int size = next - end - 12;
            Buffer.BlockCopy(bytes, end + 8, bytes, start + length, size);
            length += size;
            end = next;
        }
        using var compressed = new MemoryStream(bytes, start, length, false);
        using var raw = new ZLibStream(compressed, CompressionMode.Decompress);
        using var data = new MemoryStream();
        data.Write("IDAT"u8);
        var level = preset == 0 ? CompressionLevel.Fastest : CompressionLevel.SmallestSize;
        using (var zlib = new ZLibStream(data, level, true)) raw.CopyTo(zlib);

        Span<byte> number = stackalloc byte[4];
        BinaryPrimitives.WriteInt32BigEndian(number, (int)data.Length - 4);
        output.Write(number);
        data.WriteTo(output);
        uint crc = uint.MaxValue;
        foreach (byte value in data.GetBuffer().AsSpan(0, (int)data.Length))
            crc = (crc >> 8) ^ Table[(crc ^ value) & 255];
        BinaryPrimitives.WriteUInt32BigEndian(number, ~crc);
        output.Write(number);
        output.Write(bytes, end, (int)encoded.Length-end);
    }

    private static readonly uint[] Table = MakeTable();
    private static uint[] MakeTable()
    {
        var table = new uint[256];
        for (uint i = 0; i < table.Length; i++)
        {
            uint crc = i;
            for (int bit = 0; bit < 8; bit++)
                crc = (crc >> 1) ^ ((crc & 1) == 1 ? 0xedb88320u : 0u);
            table[i] = crc;
        }
        return table;
    }
}

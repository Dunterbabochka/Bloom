use crate::convert::Format::{self, *};
use anyhow::{ensure, Context, Result};
use std::{fs::File, io::Write, path::Path, ptr::null};
use windows::{
    core::{w, Interface, HSTRING, PWSTR},
    Win32::{
        Foundation::GENERIC_READ,
        Graphics::Imaging::*,
        System::{
            Com::{StructuredStorage::*, *},
            Variant::VARIANT,
        },
    },
};

#[cfg(test)]
mod tests;

pub fn factory() -> Result<IWICImagingFactory> {
    Ok(unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)? })
}

fn size(image: &IWICBitmapSource) -> Result<(u32, u32)> {
    let (mut width, mut height) = (0, 0);
    unsafe { image.GetSize(&mut width, &mut height)? };
    ensure!(
        width > 0 && height > 0 && u64::from(width) * u64::from(height) <= 80_000_000,
        "Размер изображения превышает 80 мегапикселей."
    );
    Ok((width, height))
}

fn decode(wic: &IWICImagingFactory, path: &Path) -> Result<IWICBitmapSource> {
    unsafe {
        let decoder = wic.CreateDecoderFromFilename(
            &HSTRING::from(path),
            None,
            GENERIC_READ,
            WICDecodeMetadataCacheOnDemand,
        )?;
        ensure!(
            decoder.GetFrameCount()? == 1,
            "Поддерживаются только однокадровые изображения."
        );
        let frame = decoder.GetFrame(0)?;
        size(&frame)?;
        let orientation = frame.GetMetadataQueryReader().ok().and_then(|reader| {
            let query = if decoder.GetContainerFormat().ok()? == GUID_ContainerFormatJpeg {
                w!("/app1/ifd/{ushort=274}")
            } else {
                w!("/ifd/{ushort=274}")
            };
            let mut value = PROPVARIANT::default();
            reader.GetMetadataByName(query, &mut value).ok()?;
            u16::try_from(&value).ok()
        });
        let (rotation, mirror) = match orientation {
            Some(2) => (WICBitmapTransformRotate0, true),
            Some(3) => (WICBitmapTransformRotate180, false),
            Some(4) => (WICBitmapTransformRotate180, true),
            Some(5) => (WICBitmapTransformRotate90, true),
            Some(6) => (WICBitmapTransformRotate90, false),
            Some(7) => (WICBitmapTransformRotate270, true),
            Some(8) => (WICBitmapTransformRotate270, false),
            _ => return Ok(frame.cast()?),
        };
        let mut src: IWICBitmapSource = frame.cast()?;
        for transform in [rotation, WICBitmapTransformFlipHorizontal]
            .into_iter()
            .take(1 + usize::from(mirror))
        {
            let rotated = wic.CreateBitmapFlipRotator()?;
            rotated.Initialize(&src, transform)?;
            src = rotated.cast()?;
        }
        Ok(src)
    }
}

fn scaled(
    wic: &IWICImagingFactory,
    image: &IWICBitmapSource,
    side: u32,
) -> Result<IWICBitmapSource> {
    let (w, h) = size(image)?;
    let dim = |x: u32| ((x as f64 * side as f64 / w.max(h) as f64).round() as u32).max(1);
    unsafe {
        let scale = wic.CreateBitmapScaler()?;
        scale.Initialize(image, dim(w), dim(h), WICBitmapInterpolationModeFant)?;
        Ok(scale.cast()?)
    }
}

pub struct Thumbnail {
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}
pub fn preview(path: &Path) -> Result<Thumbnail> {
    let wic = factory()?;
    let image = scaled(&wic, &decode(&wic, path)?, 100)?;
    let (width, height) = size(&image)?;
    let mut data = vec![0; (width * height * 4) as usize];
    unsafe {
        WICConvertBitmapSource(&GUID_WICPixelFormat32bppPBGRA, &image)?.CopyPixels(
            null(),
            width * 4,
            &mut data,
        )?;
    }
    Ok(Thumbnail {
        width,
        height,
        data,
    })
}

fn png(image: &IWICBitmapSource, path: &Path, preset: usize, icon: bool) -> Result<()> {
    let (w, h) = size(image)?;
    let (width, height) = if icon { (256, 256) } else { (w, h) };
    let input_format = unsafe { image.GetPixelFormat()? };
    let high_depth = !icon
        && [
            GUID_WICPixelFormat16bppGray,
            GUID_WICPixelFormat48bppRGB,
            GUID_WICPixelFormat64bppRGBA,
            GUID_WICPixelFormat64bppPRGBA,
        ]
        .contains(&input_format);
    let (bpp, format) = if high_depth {
        (8, GUID_WICPixelFormat64bppRGBA)
    } else {
        (4, GUID_WICPixelFormat32bppRGBA)
    };
    let mut pixels = vec![0; (width * height * bpp) as usize];
    let offset = (((height - h) / 2 * width + (width - w) / 2) * bpp) as usize;
    unsafe {
        WICConvertBitmapSource(&format, image)?.CopyPixels(
            null(),
            width * bpp,
            &mut pixels[offset..],
        )?;
    }
    if high_depth {
        // WIC returns little-endian samples. PNG stores the high byte first.
        for pair in pixels.as_chunks_mut::<2>().0 {
            pair.swap(0, 1)
        }
    }
    let mut output = File::create(path)?;
    let mut buffer = Vec::new();
    {
        let writer: &mut dyn Write = if icon { &mut buffer } else { &mut output };
        let mut encoder = png::Encoder::new(writer, width, height);
        encoder.set_color(png::ColorType::Rgba);
        if high_depth {
            encoder.set_depth(png::BitDepth::Sixteen);
        }
        encoder.set_compression(
            [
                png::Compression::Fast,
                png::Compression::Balanced,
                png::Compression::High,
            ][preset],
        );
        let mut writer = encoder.write_header()?;
        writer.write_image_data(&pixels)?;
        writer.finish()?;
    }
    if icon {
        // ICONDIR + ICONDIRENTRY. Zero denotes a dimension of 256.
        output.write_all(&[0, 0, 1, 0, 1, 0, 0, 0, 0, 0, 1, 0, 32, 0])?;
        output.write_all(&(buffer.len() as u32).to_le_bytes())?;
        output.write_all(&22u32.to_le_bytes())?;
        output.write_all(&buffer)?;
    }
    Ok(())
}

fn write_wic(
    wic: &IWICImagingFactory,
    image: &IWICBitmapSource,
    dest: &Path,
    target: Format,
    preset: usize,
) -> Result<()> {
    let (w, h) = size(image)?;
    let container = match target {
        Jpg => GUID_ContainerFormatJpeg,
        Bmp => GUID_ContainerFormatBmp,
        Tiff => GUID_ContainerFormatTiff,
        Gif => GUID_ContainerFormatGif,
        Jxr => GUID_ContainerFormatWmp,
        Png => GUID_ContainerFormatPng,
        _ => anyhow::bail!("Неподдерживаемый формат."),
    };
    unsafe {
        let stream = wic.CreateStream()?;
        stream.InitializeFromFilename(
            &HSTRING::from(dest),
            windows::Win32::Foundation::GENERIC_WRITE.0,
        )?;
        let encoder = wic.CreateEncoder(&container, null())?;
        encoder.Initialize(&stream, WICBitmapEncoderNoCache)?;
        let (mut frame, mut bag) = (None, None);
        encoder.CreateNewFrame(&mut frame, &mut bag)?;
        let frame = frame.context("Не удалось создать кадр")?;
        if matches!(target, Jpg | Jxr) {
            let (name, value) = if target == Jpg {
                (
                    w!("ImageQuality"),
                    VARIANT::from([0.70_f32, 0.85, 1.0][preset]),
                )
            } else {
                (w!("Lossless"), VARIANT::from(true))
            };
            let prop = PROPBAG2 {
                pstrName: PWSTR(name.0.cast_mut()),
                ..Default::default()
            };
            bag.as_ref()
                .context("Нет настроек кодека")?
                .Write(1, &prop, &value)?;
        }
        frame.Initialize(bag.as_ref())?;
        frame.SetSize(w, h)?;
        if matches!(target, Jpg | Bmp) {
            let mut format = GUID_WICPixelFormat24bppBGR;
            frame.SetPixelFormat(&mut format)?;
            ensure!(
                format == GUID_WICPixelFormat24bppBGR,
                "Кодек не поддерживает BGR."
            );
            // Composite premultiplied pixels onto white in bounded strips.
            let src = WICConvertBitmapSource(&GUID_WICPixelFormat32bppPBGRA, image)?;
            let rows = (1_048_576 / w).clamp(1, 128).min(h);
            let mut buf = vec![0; (w * rows * 4) as usize];
            for y in (0..h).step_by(rows as usize) {
                let count = rows.min(h - y);
                let rect = WICRect {
                    X: 0,
                    Y: y as i32,
                    Width: w as i32,
                    Height: count as i32,
                };
                src.CopyPixels(&rect, w * 4, &mut buf)?;
                for i in 0..(w * count) as usize {
                    let white = 255 - buf[4 * i + 3];
                    for j in 0..3 {
                        buf[3 * i + j] = buf[4 * i + j].saturating_add(white);
                    }
                }
                frame.WritePixels(count, w * 3, &buf[..(count * w * 3) as usize])?;
            }
        } else if target == Gif {
            let indexed = WICConvertBitmapSource(&GUID_WICPixelFormat8bppIndexed, image)?;
            frame.WriteSource(&indexed, null())?;
        } else {
            frame.WriteSource(image, null())?;
        }
        frame.Commit()?;
        encoder.Commit()?;
    }
    Ok(())
}

pub fn encode(
    source: &Path,
    dest: &Path,
    target: Format,
    preset: usize,
    progress: &impl Fn(u8),
) -> Result<()> {
    let wic = factory()?;
    let image = decode(&wic, source).context("Не удалось прочитать изображение")?;
    let expected = if target == Ico {
        (256, 256)
    } else {
        size(&image)?
    };
    progress(25);
    match target {
        Ico => png(&scaled(&wic, &image, 256)?, dest, 1, true)?,
        Png if preset != 1 => png(&image, dest, preset, false)?,
        _ => write_wic(&wic, &image, dest, target, preset)?,
    }
    drop(image);
    progress(90);
    let saved = decode(&wic, dest)?;
    ensure!(size(&saved)? == expected, "Неверный размер результата.");
    unsafe {
        wic.CreateBitmapFromSource(&saved, WICBitmapCacheOnLoad)?;
    }
    Ok(())
}

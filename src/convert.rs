use crate::media::Tools;
use anyhow::{bail, ensure, Context, Result};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, ErrorKind},
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
};
use windows::{
    core::HSTRING,
    Win32::{Storage::FileSystem::*, System::Com::*, UI::Shell::*},
};

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Format {
    Png,
    Jpg,
    Gif,
    Jxr,
    Bmp,
    Ico,
    Tiff,
    Wav,
    Mp3,
    Flac,
    M4a,
    Aac,
    Ogg,
    Opus,
    Mp4,
    Mkv,
    Mov,
    Webm,
    Avi,
    Wmv,
}
use Format::*;
#[cfg(test)]
mod tests;
const IMAGES: [Format; 7] = [Png, Jpg, Gif, Jxr, Bmp, Ico, Tiff];
const AUDIO: [Format; 7] = [Mp3, Wav, Flac, M4a, Aac, Ogg, Opus];
const VIDEO: [Format; 6] = [Mp4, Mkv, Mov, Webm, Avi, Wmv];

impl Format {
    pub fn parse(path: &Path) -> Result<Self> {
        let ext = path
            .extension()
            .unwrap_or_default()
            .to_string_lossy()
            .to_ascii_uppercase();
        match ext.as_str() {
            "JPEG" => Ok(Jpg),
            "TIF" => Ok(Tiff),
            _ => IMAGES
                .into_iter()
                .chain(AUDIO)
                .chain(VIDEO)
                .find(|f| f.name() == ext)
                .context("Формат не поддерживается. Выберите изображение, аудио или видео."),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Png => "PNG",
            Jpg => "JPG",
            Gif => "GIF",
            Jxr => "JXR",
            Bmp => "BMP",
            Ico => "ICO",
            Tiff => "TIFF",
            Wav => "WAV",
            Mp3 => "MP3",
            Flac => "FLAC",
            M4a => "M4A",
            Aac => "AAC",
            Ogg => "OGG",
            Opus => "OPUS",
            Mp4 => "MP4",
            Mkv => "MKV",
            Mov => "MOV",
            Webm => "WEBM",
            Avi => "AVI",
            Wmv => "WMV",
        }
    }

    pub fn is_image(self) -> bool {
        IMAGES.contains(&self)
    }

    pub fn is_video(self) -> bool {
        VIDEO.contains(&self)
    }

    pub fn targets(self) -> Vec<Self> {
        if self.is_video() {
            return VIDEO
                .into_iter()
                .filter(|&f| f != self)
                .chain([Mp3])
                .collect();
        }
        let formats = if self.is_image() { IMAGES } else { AUDIO };
        formats.into_iter().filter(|&f| f != self).collect()
    }

    pub fn options(self) -> Option<&'static [&'static str]> {
        match self {
            Png => Some(&["Быстро", "Баланс", "Сильное сжатие"]),
            Jpg => Some(&["70%", "85%", "100%"]),
            Mp3 => Some(&["128 кбит/с", "192 кбит/с", "320 кбит/с"]),
            f if f.is_video() => Some(&["Быстро", "Полный"]),
            _ => None,
        }
    }
}

pub struct Output {
    pub path: PathBuf,
    pub warning: Option<String>,
}

#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Progress {
    pub percent: u8,
    pub remaining: Option<u32>,
}

impl From<u8> for Progress {
    fn from(percent: u8) -> Self {
        Self {
            percent,
            remaining: None,
        }
    }
}

fn digest(mut input: &File) -> Result<Vec<u8>> {
    let mut sha = Sha256::new();
    io::copy(&mut input, &mut sha)?;
    Ok(sha.finalize().to_vec())
}

fn lock(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ.0)
        .open(path)
}

pub fn run(
    tools: &Tools,
    source: &Path,
    target: Format,
    preset: usize,
    replace: bool,
    progress: impl Fn(Progress),
) -> Result<Output> {
    let start = std::time::Instant::now();
    let option = target
        .options()
        .and_then(|o| o.get(preset))
        .copied()
        .unwrap_or("default");
    log_event!(
        "CONVERT start input={} target={} option={option} replace={replace}",
        source.display(),
        target.name()
    );
    let result = convert(tools, source, target, preset, replace, progress, recycle);
    match &result {
        Ok(output) => log_event!(
            "CONVERT done output={} bytes={:?} elapsed={:?} warning={:?}",
            output.path.display(),
            output.path.metadata().ok().map(|m| m.len()),
            start.elapsed(),
            output.warning
        ),
        Err(e) => log_event!("ERROR conversion elapsed={:?}: {e:#}", start.elapsed()),
    }
    result
}

fn convert(
    tools: &Tools,
    source: &Path,
    target: Format,
    preset: usize,
    replace: bool,
    progress: impl Fn(Progress),
    trash: impl FnOnce(&Path) -> Result<()>,
) -> Result<Output> {
    let format = Format::parse(source)?;
    ensure!(
        preset < target.options().map_or(3, |options| options.len())
            && format.targets().contains(&target),
        "Неверные параметры конвертации."
    );
    // Extracting a soundtrack must never send the video to the recycle bin.
    let replace = replace && !(format.is_video() && target == Mp3);
    let source = std::path::absolute(source)?;
    let dir = source.parent().context("Нет родительской папки")?;
    let stem = source.file_stem().context("Нет имени файла")?;
    let ext = format!(".{}", target.name().to_ascii_lowercase());
    let input = lock(&source)?;
    log_event!(
        "INPUT format={} bytes={:?} recycle={replace}",
        format.name(),
        input.metadata().ok().map(|m| m.len())
    );
    let original = replace.then(|| digest(&input)).transpose()?;
    progress(5.into());
    let mut temp = tempfile::Builder::new()
        .prefix(".bloom-")
        .suffix(&ext)
        .tempfile_in(dir)?
        .into_temp_path();
    if format.is_image() {
        crate::imaging::encode(&source, &temp, target, preset, &|p: u8| {
            log_event!("IMAGE progress={p}%");
            progress(p.into());
        })?;
    } else {
        crate::media::encode(tools, &source, &temp, format, target, preset, &progress)?;
    }
    File::options().write(true).open(&temp)?.sync_all()?;
    log_event!("OUTPUT verified temporary={}", temp.display());
    // The final rename is the arbitration point, including for concurrent conversions.
    let mut index = 1u32;
    let path = loop {
        let mut name = stem.to_owned();
        if index > 1 {
            name.push(format!(" ({index})"));
        }
        name.push(&ext);
        let path = dir.join(name);
        match temp.persist_noclobber(&path) {
            Ok(()) => break path,
            Err(e) if e.error.kind() == ErrorKind::AlreadyExists || path.exists() => {
                log_event!("OUTPUT name occupied {}", path.display());
                temp = e.path;
                index += 1;
            }
            Err(e) => return Err(e.error.into()),
        }
    };
    drop(input);
    let warning = original.and_then(|hash| {
        let check = || -> Result<()> {
            let root = dir.ancestors().last().context("Неизвестный диск")?;
            ensure!(
                fs::symlink_metadata(&source)?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0
                    == 0
                    && unsafe { GetDriveTypeW(&HSTRING::from(root)) } == 3,
                "Для этого расположения замена отключена."
            );
            let _output = lock(&path)?;
            ensure!(digest(&lock(&source)?)? == hash, "Исходный файл изменился.");
            trash(&source)?;
            log_event!("RECYCLE success {}", source.display());
            Ok(())
        };
        check().err().map(|e| {
            format!("Результат сохранён. Не удалось переместить оригинал в корзину. {e:#}")
        })
    });
    progress(100.into());
    Ok(Output { path, warning })
}

// IFileOperation needs an STA. Never retry a failed recycle as a file deletion.
fn recycle(path: &Path) -> Result<()> {
    let path = path.to_owned();
    std::thread::spawn(move || unsafe {
        let _apartment = crate::Apartment::sta()?;
        let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(path.as_path()), None)?;
        let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_INPROC_SERVER)?;
        op.SetOperationFlags(
            FOFX_RECYCLEONDELETE | FOF_SILENT | FOF_NOERRORUI | FOF_WANTNUKEWARNING,
        )?;
        op.DeleteItem(&item, None)?;
        op.PerformOperations()?;
        if op.GetAnyOperationsAborted()?.as_bool() {
            bail!("Операция отменена.");
        }
        Ok(())
    })
    .join()
    .map_err(|_| anyhow::anyhow!("Ошибка корзины"))?
}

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
}
use Format::*;
#[cfg(test)]
mod tests;
const IMAGES: [Format; 7] = [Png, Jpg, Gif, Jxr, Bmp, Ico, Tiff];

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
            "WAV" => Ok(Wav),
            _ => IMAGES
                .into_iter()
                .find(|f| f.name() == ext)
                .context("Выберите JPG, PNG, GIF, JXR, BMP, ICO, TIFF или WAV."),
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
        }
    }

    pub fn targets(self) -> Vec<Self> {
        match self {
            Wav => vec![Mp3],
            Mp3 => vec![],
            _ => IMAGES.into_iter().filter(|x| *x != self).collect(),
        }
    }

    pub fn options(self) -> Option<[&'static str; 3]> {
        match self {
            Png => Some(["Быстро", "Баланс", "Сильное сжатие"]),
            Jpg => Some(["70%", "85%", "100%"]),
            Mp3 => Some(["128 кбит/с", "192 кбит/с", "320 кбит/с"]),
            _ => None,
        }
    }
}

pub struct Output {
    pub path: PathBuf,
    pub warning: Option<String>,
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
    source: &Path,
    target: Format,
    preset: usize,
    replace: bool,
    progress: impl Fn(u8),
) -> Result<Output> {
    convert(source, target, preset, replace, progress, recycle)
}

fn convert(
    source: &Path,
    target: Format,
    preset: usize,
    replace: bool,
    progress: impl Fn(u8),
    trash: impl FnOnce(&Path) -> Result<()>,
) -> Result<Output> {
    ensure!(
        preset <= 2 && Format::parse(source)?.targets().contains(&target),
        "Неверные параметры конвертации."
    );
    let source = std::path::absolute(source)?;
    let dir = source.parent().context("Нет родительской папки")?;
    let stem = source.file_stem().context("Нет имени файла")?;
    let ext = format!(".{}", target.name().to_ascii_lowercase());
    let input = lock(&source)?;
    let original = replace.then(|| digest(&input)).transpose()?;
    progress(5);
    let mut temp = tempfile::Builder::new()
        .prefix(".bloom-")
        .suffix(&ext)
        .tempfile_in(dir)?
        .into_temp_path();
    if target == Mp3 {
        crate::audio::encode(&source, &temp, preset, &progress)?;
    } else {
        crate::imaging::encode(&source, &temp, target, preset, &progress)?;
    }
    File::options().write(true).open(&temp)?.sync_all()?;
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
            trash(&source)
        };
        check().err().map(|e| {
            format!("Результат сохранён. Не удалось переместить оригинал в корзину. {e:#}")
        })
    });
    progress(100);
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

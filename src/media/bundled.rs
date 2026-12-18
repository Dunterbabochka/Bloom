use super::Tools;
use anyhow::{ensure, Context, Result};
use flate2::read::GzDecoder;
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io,
    os::windows::fs::OpenOptionsExt,
    path::{Path, PathBuf},
};
use windows::Win32::Storage::FileSystem::FILE_SHARE_READ;

// Keep both executables read-locked for the session. Drop the locks before TempDir.
pub(super) struct Extracted {
    _locks: [File; 2],
    dir: tempfile::TempDir,
}

fn unpack(dir: &Path, name: &str, data: &[u8], expected: &str) -> Result<File> {
    let start = std::time::Instant::now();
    let path = dir.join(name);
    io::copy(&mut GzDecoder::new(data), &mut File::create_new(&path)?)?;
    let mut file = File::options()
        .read(true)
        .share_mode(FILE_SHARE_READ.0)
        .open(&path)?;
    let mut hash = Sha256::new();
    io::copy(&mut file, &mut hash)?;
    ensure!(
        format!("{:X}", hash.finalize()) == expected,
        "Ошибка проверки {name}."
    );
    log_event!("BUNDLE {name} sha256=ok elapsed={:?}", start.elapsed());
    Ok(file)
}

impl Extracted {
    fn new() -> Result<Self> {
        let dir = tempfile::Builder::new().prefix("Bloom-").tempdir()?;
        log_event!("BUNDLE unpacking into {}", dir.path().display());
        let locks = std::thread::scope(|scope| -> Result<_> {
            let ffmpeg = std::thread::Builder::new().spawn_scoped(scope, || {
                unpack(
                    dir.path(),
                    "ffmpeg.exe",
                    include_bytes!("../../.build/ffmpeg.exe.gz"),
                    include_str!("../../.build/ffmpeg.exe.gz.sha256"),
                )
            })?;
            let ffprobe = unpack(
                dir.path(),
                "ffprobe.exe",
                include_bytes!("../../.build/ffprobe.exe.gz"),
                include_str!("../../.build/ffprobe.exe.gz.sha256"),
            )?;
            let ffmpeg = ffmpeg
                .join()
                .map_err(|_| anyhow::anyhow!("Поток распаковки FFmpeg завершился."))??;
            Ok([ffmpeg, ffprobe])
        })?;
        Ok(Self { _locks: locks, dir })
    }
}

impl Tools {
    pub fn directory(&self) -> Result<Option<PathBuf>> {
        let mut slot = self
            .extracted
            .lock()
            .map_err(|_| anyhow::anyhow!("Ошибка подготовки FFmpeg."))?;
        let files = match slot.as_ref() {
            Some(files) => files,
            None => slot.insert(
                Extracted::new().context("Не удалось распаковать FFmpeg во временную папку.")?,
            ),
        };
        Ok(Some(files.dir.path().to_owned()))
    }
}

#[test]
fn session_lifetime() -> Result<()> {
    let tools = Tools::default();
    let worker = tools.clone();
    assert!(tools.extracted.lock().unwrap().is_none());
    let dir = worker.directory()?.unwrap();
    assert_eq!(tools.directory()?.as_ref(), Some(&dir));
    drop(worker);
    for name in ["ffmpeg.exe", "ffprobe.exe"] {
        let path = dir.join(name);
        assert!(path.is_file());
        assert!(File::options().write(true).open(path).is_err());
    }
    drop(tools);
    assert!(!dir.exists());
    Ok(())
}

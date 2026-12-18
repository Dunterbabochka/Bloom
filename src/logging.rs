use anyhow::{Context, Result};
use std::{
    env, fmt,
    fs::{self, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
};
use windows::Win32::System::SystemInformation::GetLocalTime;

macro_rules! log_event {
    ($($arg:tt)*) => { $crate::logging::record(format_args!($($arg)*)) };
}

const LIMIT: u64 = 5 * 1024 * 1024;
static DIRECTORY: OnceLock<PathBuf> = OnceLock::new();
static WRITER: Mutex<()> = Mutex::new(());

pub fn init() {
    let local = env::var_os("LOCALAPPDATA").map(PathBuf::from);
    for base in local.into_iter().chain([env::temp_dir()]) {
        let dir = base.join("BloomConverter").join("logs");
        if fs::create_dir_all(&dir).is_ok() && append(&dir, "APP start", LIMIT).is_ok() {
            let _ = DIRECTORY.set(dir);
            break;
        }
    }
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        log_event!(
            "PANIC {info} {}",
            std::backtrace::Backtrace::force_capture()
        );
        previous(info);
    }));
    log_event!(
        "APP version={} bundled={} threads={} exe={:?}",
        env!("CARGO_PKG_VERSION"),
        cfg!(feature = "bundled-ffmpeg"),
        std::thread::available_parallelism().map_or(1, |n| n.get()),
        env::current_exe().ok()
    );
}

pub fn open_folder() -> Result<()> {
    let dir = DIRECTORY.get().context("Не удалось создать папку логов.")?;
    fs::create_dir_all(dir)?;
    let explorer = PathBuf::from(env::var_os("SystemRoot").context("Не найдена папка Windows.")?)
        .join("explorer.exe");
    std::process::Command::new(explorer).arg(dir).spawn()?;
    Ok(())
}

pub fn record(message: fmt::Arguments<'_>) {
    let Some(dir) = DIRECTORY.get() else { return };
    let line = message.to_string().replace(['\r', '\n'], " ");
    let _guard = WRITER.lock().unwrap_or_else(|e| e.into_inner());
    // A locked log or a full drive must not interrupt a conversion.
    if let Err(e) = append(dir, &line, LIMIT) {
        if e.kind() == io::ErrorKind::NotFound && fs::create_dir_all(dir).is_ok() {
            let _ = append(dir, &line, LIMIT);
        }
    }
}

fn append(dir: &Path, line: &str, limit: u64) -> io::Result<()> {
    let file = dir.join("Bloom.log");
    if file.metadata().is_ok_and(|m| m.len() >= limit) {
        let last = dir.join("Bloom.1.log");
        if last.exists() {
            fs::rename(&last, dir.join("Bloom.2.log"))?;
        }
        fs::rename(&file, last)?;
    }
    let t = unsafe { GetLocalTime() };
    let entry = format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:03} [{}] {line}\r\n",
        t.wYear,
        t.wMonth,
        t.wDay,
        t.wHour,
        t.wMinute,
        t.wSecond,
        t.wMilliseconds,
        std::process::id()
    );
    OpenOptions::new()
        .append(true)
        .create(true)
        .open(file)?
        .write_all(entry.as_bytes())
}

#[test]
fn log_rotation() -> Result<()> {
    let dir = tempfile::tempdir()?;
    for line in ["первый", "второй", "третий", "четвёртый"] {
        append(dir.path(), line, 1)?;
    }
    for (name, value) in [
        ("Bloom.log", "четвёртый"),
        ("Bloom.1.log", "третий"),
        ("Bloom.2.log", "второй"),
    ] {
        assert!(fs::read_to_string(dir.path().join(name))?.contains(value));
    }
    assert_eq!(dir.path().read_dir()?.count(), 3);
    Ok(())
}

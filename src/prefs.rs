use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::{env, fs, io::Write, path::PathBuf};
use windows::{
    core::{w, HSTRING, PCWSTR},
    Win32::{
        System::{
            Registry::*,
            SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX},
        },
        UI::WindowsAndMessaging::{GetSystemMetrics, SM_REMOTESESSION},
    },
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Theme {
    System,
    Light,
    Dark,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Effects {
    Auto,
    Full,
    Lite,
}

impl Effects {
    pub fn lite(self) -> bool {
        static LOW_SPEC: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        match self {
            Self::Full => false,
            Self::Lite => true,
            Self::Auto => {
                (unsafe { GetSystemMetrics(SM_REMOTESESSION) != 0 })
                    || *LOW_SPEC.get_or_init(|| {
                        let mut memory = MEMORYSTATUSEX {
                            dwLength: size_of::<MEMORYSTATUSEX>() as u32,
                            ..Default::default()
                        };
                        let ram = unsafe { GlobalMemoryStatusEx(&mut memory) }
                            .ok()
                            .map(|_| memory.ullTotalPhys);
                        let threads = std::thread::available_parallelism().ok().map(|n| n.get());
                        low_spec(threads, ram)
                    })
            }
        }
    }
}

fn low_spec(threads: Option<usize>, ram: Option<u64>) -> bool {
    threads.is_some_and(|n| n <= 2) || ram.is_some_and(|bytes| bytes <= 4 * 1024 * 1024 * 1024)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct Prefs {
    pub scale: i32,
    pub theme: Theme,
    pub effects: Effects,
    pub replace_original: bool,
    pub hotkey: char,
    pub use_control: bool,
}
impl Default for Prefs {
    fn default() -> Self {
        Self {
            scale: 100,
            theme: Theme::System,
            effects: Effects::Auto,
            replace_original: false,
            hotkey: 'Q',
            use_control: false,
        }
    }
}

impl Prefs {
    fn path() -> Result<PathBuf> {
        Ok(PathBuf::from(env::var("LOCALAPPDATA")?)
            .join("BloomConverter")
            .join("settings-rust.json"))
    }
    pub fn load() -> Result<Self> {
        let path = Self::path()?;
        if !path.try_exists()? {
            return Ok(Self::default());
        }
        Self::read(&fs::read(path)?)
    }
    fn read(data: &[u8]) -> Result<Self> {
        let mut p: Self = serde_json::from_slice(data)?;
        p.scale = p.scale.clamp(75, 150) / 5 * 5;
        if !p.hotkey.is_ascii_uppercase() {
            p.hotkey = 'Q';
        }
        Ok(p)
    }
    pub fn save(self) -> Result<()> {
        let path = Self::path()?;
        let dir = path.parent().unwrap();
        fs::create_dir_all(dir)?;
        let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
        tmp.write_all(&serde_json::to_vec_pretty(&self)?)?;
        tmp.persist(path)?;
        log_event!("SETTINGS saved={self:?}");
        Ok(())
    }
    pub fn shortcut(self) -> String {
        format!(
            "{}Alt + {}",
            if self.use_control { "Ctrl + " } else { "" },
            self.hotkey
        )
    }
    pub fn dark(self) -> bool {
        self.theme == Theme::Dark
            || (self.theme == Theme::System
                && dword(
                    w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
                    w!("AppsUseLightTheme"),
                ) == Some(0))
    }
}

pub fn dword(key: PCWSTR, name: PCWSTR) -> Option<u32> {
    let mut v = 0u32;
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key,
            name,
            RRF_RT_REG_DWORD,
            None,
            Some((&mut v as *mut u32).cast()),
            Some(&mut 4),
        )
        .ok()
        .ok()?;
    }
    Some(v)
}

const RUN: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const NAME: PCWSTR = w!("BloomConverterRust");
fn command() -> Result<HSTRING> {
    Ok(HSTRING::from(format!(
        "\"{}\" --tray",
        env::current_exe()?.display()
    )))
}
pub fn startup() -> bool {
    let mut data = [0u16; 2048];
    let mut bytes = 4096;
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            RUN,
            NAME,
            RRF_RT_REG_SZ,
            None,
            Some(data.as_mut_ptr().cast()),
            Some(&mut bytes),
        )
        .is_ok()
            && command().is_ok_and(|s| s[..] == data[..(bytes as usize / 2).saturating_sub(1)])
    }
}
pub fn set_startup(on: bool) -> Result<()> {
    log_event!("SETTINGS set startup={on}");
    unsafe {
        if on {
            let cmd = command()?;
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                RUN,
                NAME,
                REG_SZ.0,
                Some(cmd.as_ptr().cast()),
                (cmd.len() as u32 + 1) * 2,
            )
            .ok()?;
        } else if startup() {
            RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, NAME).ok()?;
        }
    }
    Ok(())
}

#[test]
fn effect_modes() {
    assert!(low_spec(Some(2), Some(16 << 30)));
    assert!(low_spec(Some(8), Some(4 << 30)));
    assert!(!low_spec(Some(4), Some(8 << 30)));
    assert!(!low_spec(None, None));
    assert!(Effects::Lite.lite());
    assert!(!Effects::Full.lite());
    let p = Prefs::read(br#"{"Effects":"Lite"}"#).unwrap();
    assert_eq!(p.effects, Effects::Lite);
    assert_eq!(Prefs::read(&serde_json::to_vec(&p).unwrap()).unwrap(), p);
}

#[test]
fn settings() {
    let p = Prefs::read(br#"{"Scale":158,"Theme":"Dark","Hotkey":"!"}"#).unwrap();
    assert_eq!(
        p,
        Prefs {
            scale: 150,
            theme: Theme::Dark,
            ..Default::default()
        }
    );
    assert_eq!(Prefs::read(&serde_json::to_vec(&p).unwrap()).unwrap(), p);
}

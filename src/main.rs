#![windows_subsystem = "windows"]
#[macro_use]
mod logging;
mod audio;
mod canvas;
mod convert;
mod imaging;
mod media;
mod motion;
mod prefs;
mod shell;
mod view;
mod wheel;

use anyhow::Result;
use windows::Win32::System::WinRT::*;

struct Apartment;
impl Apartment {
    fn sta() -> Result<Self> {
        unsafe { RoInitialize(RO_INIT_SINGLETHREADED)? };
        Ok(Self)
    }
    fn mta() -> Result<Self> {
        unsafe { RoInitialize(RO_INIT_MULTITHREADED)? };
        Ok(Self)
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { RoUninitialize() }
    }
}

mod app;
mod overlay;
fn main() {
    logging::init();
    if let Err(e) = app::run() {
        log_event!("ERROR unhandled: {e:#}");
        app::warn(&format!("{e:#}"));
    }
    log_event!("APP exit");
}

use crate::{
    canvas::Canvas,
    convert::{self, Format, Output},
    imaging::{self, Thumbnail},
    prefs::Prefs,
    view,
    wheel::Wheel,
    Apartment,
};
use anyhow::Result;
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicU8, Ordering},
        mpsc::{channel, Receiver},
        Arc,
    },
    thread,
    time::{Duration, Instant},
};
use windows::Win32::{
    Foundation::*,
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

pub struct Overlay {
    pub hwnd: HWND,
    path: PathBuf,
    prefs: Prefs,
    wheel: Wheel,
    origin: POINT,
    pos: POINT,
    scale: f32,
    held: bool,
    thumbnail: Option<Thumbnail>,
    loading: Receiver<Thumbnail>,
    state: State,
}
enum State {
    Menu,
    Working {
        progress: Arc<AtomicU8>,
        shown: u8,
        label: String,
        result: Receiver<Result<Output>>,
    },
    Done(String, Instant),
}

pub fn down(key: u32) -> bool {
    unsafe { GetAsyncKeyState(key as i32) < 0 }
}
pub fn held(p: Prefs) -> bool {
    down(p.hotkey as u32) && down(VK_MENU.0.into()) && (!p.use_control || down(VK_CONTROL.0.into()))
}
impl Overlay {
    pub fn new(hwnd: HWND, path: PathBuf, prefs: Prefs, origin: POINT, held: bool) -> Result<Self> {
        let source = Format::parse(&path)?;
        let (area, dpi) = crate::app::screen(origin);
        let scale = dpi * prefs.scale as f32 / 100.;
        let r = (150. * scale).ceil() as i32;
        let pos = POINT {
            x: (origin.x - r).clamp(area.left, (area.right - r * 2).max(area.left)),
            y: (origin.y - r).clamp(area.top, (area.bottom - r * 2).max(area.top)),
        };
        let (tx, loading) = channel();
        if source != Format::Wav {
            let input = path.clone();
            thread::spawn(move || {
                if let Ok(_apt) = Apartment::mta() {
                    if let Ok(thumb) = imaging::preview(&input) {
                        let _ = tx.send(thumb);
                    }
                }
            });
        }
        let menu = Self {
            hwnd,
            path,
            prefs,
            wheel: Wheel::new(source),
            origin,
            pos,
            scale,
            held,
            thumbnail: None,
            loading,
            state: State::Menu,
        };
        menu.draw()?;
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = SetForegroundWindow(hwnd);
        }
        Ok(menu)
    }
    fn draw(&self) -> Result<()> {
        let c = Canvas::new(300., 300., self.scale)?;
        c.transform(150., 150., 1.);
        let dark = self.prefs.dark();
        match &self.state {
            State::Menu => view::wheel(&c, &self.wheel, dark, self.thumbnail.as_ref())?,
            State::Working { shown, label, .. } => view::status(&c, *shown, label, dark)?,
            State::Done(label, _) => view::status(&c, 100, label, dark)?,
        }
        c.finish()?;
        c.present(self.hwnd, self.pos)
    }
    pub fn busy(&self) -> bool {
        matches!(self.state, State::Working { .. })
    }
    fn local(&self, p: POINT) -> (f32, f32) {
        (
            (p.x - self.pos.x) as f32 / self.scale - 150.,
            (p.y - self.pos.y) as f32 / self.scale - 150.,
        )
    }

    pub fn select(&mut self, point: POINT) -> Result<bool> {
        if !matches!(self.state, State::Menu) {
            return Ok(true);
        }
        let (x, y) = self.local(point);
        let Some((target, preset)) = self.wheel.hit(x, y) else {
            return Ok(false);
        };
        let (tx, result) = channel();
        let progress = Arc::new(AtomicU8::new(0));
        let worker = progress.clone();
        let path = self.path.clone();
        let replace = self.prefs.replace_original;
        self.state = State::Working {
            progress,
            shown: 0,
            label: format!("{} → {}", self.wheel.source.name(), target.name()),
            result,
        };
        self.draw()?;
        thread::spawn(move || {
            let _ = tx.send(Apartment::mta().and_then(|_apt| {
                convert::run(&path, target, preset, replace, |v| {
                    worker.store(v.min(99), Ordering::Relaxed)
                })
            }));
        });
        Ok(true)
    }
    pub fn tick(&mut self, point: POINT) -> Result<bool> {
        let (x, y) = self.local(point);
        match &mut self.state {
            State::Menu => {
                if down(VK_ESCAPE.0.into()) || down(VK_RBUTTON.0.into()) {
                    return Ok(false);
                }
                if self.held && !held(self.prefs) {
                    if (point.x - self.origin.x).abs() < 5 && (point.y - self.origin.y).abs() < 5 {
                        return Ok(false);
                    }
                    return self.select(point);
                }
                let mut changed = self.wheel.hover(x, y, Instant::now());
                if let Ok(img) = self.loading.try_recv() {
                    self.thumbnail = Some(img);
                    changed = true;
                }
                if changed {
                    self.draw()?;
                }
            }
            State::Working {
                progress,
                shown,
                result,
                ..
            } => match result.try_recv() {
                Ok(output) => {
                    let output = output?;
                    self.state = State::Done(
                        output
                            .path
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .into_owned(),
                        Instant::now(),
                    );
                    self.draw()?;
                    if let Some(msg) = output.warning {
                        crate::app::warn(&msg);
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    anyhow::bail!("Поток конвертации завершился.")
                }
                Err(_) => {
                    let value = progress.load(Ordering::Relaxed);
                    if value != *shown {
                        *shown = value;
                        self.draw()?;
                    }
                }
            },
            State::Done(_, time) => return Ok(time.elapsed() < Duration::from_millis(1500)),
        }
        Ok(true)
    }
}
impl Drop for Overlay {
    fn drop(&mut self) {
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
    }
}

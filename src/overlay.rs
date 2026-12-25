use crate::{
    canvas::Canvas,
    convert::{self, Format, Output, Progress},
    imaging::{self, Thumbnail},
    motion::{fraction, out},
    prefs::Prefs,
    view,
    wheel::{ModeBar, Wheel},
    Apartment,
};
use anyhow::Result;
use std::{
    path::PathBuf,
    sync::{
        mpsc::{channel, Receiver, TryRecvError},
        Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};
use windows::Win32::{
    Foundation::*,
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

pub struct Overlay {
    tools: crate::media::Tools,
    hwnd: HWND,
    path: PathBuf,
    canvas: Canvas,
    dark: bool,
    wheel: Wheel,
    origin: POINT,
    pos: POINT,
    center_y: f32,
    scale: f32,
    held: bool,
    prefs: Prefs,
    thumbnail: Option<Thumbnail>,
    loading: Receiver<Thumbnail>,
    state: State,
    started: Instant,
    last: Option<Frame>,
}

enum State {
    Menu,
    Closing(f32),
    Working {
        from: f32,
        progress: Arc<Mutex<Progress>>,
        label: String,
        result: Receiver<Result<Output>>,
    },
    Done(String),
}

// The timer still checks keyboard release, but a stationary menu, a paused
// encoder or a completed check mark doesn't require another Direct2D frame.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Frame {
    Flower(f32),
    Status {
        value: Progress,
        reveal: f32,
        opacity: f32,
    },
    Blank,
}

fn opening(elapsed: Duration, animate: bool) -> f32 {
    if animate {
        0.08 + 0.92 * out(fraction(elapsed, 170))
    } else {
        1.
    }
}

fn closing(from: f32, elapsed: Duration, animate: bool) -> f32 {
    if animate {
        from * (1. - fraction(elapsed, 120).powi(2))
    } else {
        0.
    }
}

fn working(from: f32, elapsed: Duration, value: Progress, animate: bool) -> Frame {
    let remaining = closing(from, elapsed, animate);
    if remaining > 0. {
        return Frame::Flower(remaining);
    }
    let Some(visible) = elapsed.checked_sub(Duration::from_millis(300)) else {
        return Frame::Blank;
    };
    let reveal = if animate {
        out(fraction(visible, 120))
    } else {
        1.
    };
    Frame::Status {
        value,
        reveal,
        opacity: reveal,
    }
}

fn done(elapsed: Duration, animate: bool) -> Option<Frame> {
    let hold = Duration::from_millis(1500);
    let fade = elapsed.saturating_sub(hold);
    if elapsed >= hold && (!animate || fade >= Duration::from_millis(150)) {
        return None;
    }
    Some(Frame::Status {
        value: 100.into(),
        reveal: if animate { fraction(elapsed, 180) } else { 1. },
        opacity: 1. - fraction(fade, 150).powi(2),
    })
}

pub fn down(key: u32) -> bool {
    unsafe { GetAsyncKeyState(key as i32) < 0 }
}
pub fn held(p: Prefs) -> bool {
    down(p.hotkey as u32) && down(VK_MENU.0.into()) && (!p.use_control || down(VK_CONTROL.0.into()))
}
impl Overlay {
    pub fn new(
        tools: crate::media::Tools,
        hwnd: HWND,
        path: PathBuf,
        prefs: Prefs,
        origin: POINT,
        held: bool,
    ) -> Result<Self> {
        let source = Format::parse(&path)?;
        let (area, dpi) = crate::app::screen(origin);
        let scale = dpi * prefs.scale as f32 / 100.;
        let center_y = 150. + if source.is_video() { ModeBar::LIFT } else { 0. };
        let r = (150. * scale).ceil() as i32;
        let top = (center_y * scale).ceil() as i32;
        let pos = POINT {
            x: (origin.x - r).clamp(area.left, (area.right - r * 2).max(area.left)),
            y: (origin.y - top).clamp(area.top, (area.bottom - top - r).max(area.top)),
        };
        let (tx, loading) = channel();
        if source.is_image() {
            let input = path.clone();
            thread::spawn(move || {
                if let Ok(_apt) = Apartment::mta() {
                    if let Ok(thumb) = imaging::preview(&input) {
                        let _ = tx.send(thumb);
                    }
                }
            });
        }
        let wheel = if source.is_video() {
            Wheel::with_size(source, path.metadata().ok().map(|m| m.len()))
        } else {
            Wheel::new(source)
        };
        let mut menu = Self {
            tools,
            hwnd,
            path,
            canvas: Canvas::new(300., center_y + 150., scale)?,
            dark: prefs.dark(),
            wheel,
            origin,
            pos,
            center_y,
            scale,
            held,
            prefs,
            thumbnail: None,
            loading,
            state: State::Menu,
            started: Instant::now(),
            last: None,
        };
        menu.present(Frame::Flower(opening(Duration::ZERO, menu.wheel.animate)))?;
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = SetForegroundWindow(hwnd);
        }
        menu.started = Instant::now();
        Ok(menu)
    }

    fn present(&mut self, frame: Frame) -> Result<()> {
        if self.last == Some(frame) {
            return Ok(());
        }
        let c = &self.canvas;
        c.begin();
        c.transform(150., self.center_y, 1.);
        let dark = self.dark;
        if matches!(self.state, State::Menu) {
            c.input_area(self.wheel.option_area())?;
        }
        match frame {
            Frame::Flower(reveal) => {
                view::wheel(c, &self.wheel, dark, self.thumbnail.as_ref(), reveal)?
            }
            Frame::Status {
                value,
                reveal,
                opacity,
            } => {
                let label = match &self.state {
                    State::Working { label, .. } | State::Done(label) => label,
                    _ => unreachable!(),
                };
                let timed;
                let label = if let Some(seconds) = value.remaining {
                    timed = format!("{label} · ≈{}:{:02}", seconds / 60, seconds % 60);
                    &timed
                } else {
                    label
                };
                c.opacity(opacity, || {
                    view::status(c, value.percent, label, dark, reveal)
                })?;
            }
            Frame::Blank => {}
        }
        c.finish()?;
        c.present(self.hwnd, self.pos)?;
        self.last = Some(frame);
        Ok(())
    }

    pub fn animating(&self) -> bool {
        if !self.wheel.animate {
            return false;
        }
        match (&self.state, self.last) {
            (State::Menu, Some(Frame::Flower(t))) => t < 1. || self.wheel.moving(),
            (State::Closing(_), _) | (State::Working { .. }, Some(Frame::Flower(_))) => true,
            (State::Done(_), Some(Frame::Status { reveal, .. })) => {
                reveal < 1. || self.started.elapsed() >= Duration::from_millis(1500)
            }
            (State::Working { .. }, Some(Frame::Status { reveal, .. })) => reveal < 1.,
            _ => false,
        }
    }

    pub fn busy(&self) -> bool {
        matches!(self.state, State::Working { .. })
    }

    fn local(&self, p: POINT) -> (f32, f32) {
        (
            (p.x - self.pos.x) as f32 / self.scale - 150.,
            (p.y - self.pos.y) as f32 / self.scale - self.center_y,
        )
    }

    fn ignore_mouse(&self, ignore: bool) {
        // The popup is reused. Only the selector owns pointer input.
        unsafe {
            let style = GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE);
            let flag = WS_EX_TRANSPARENT.0 as isize;
            let updated = if ignore { style | flag } else { style & !flag };
            if style != updated {
                SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, updated);
            }
        }
    }

    fn begin_exit(&mut self) -> f32 {
        self.ignore_mouse(true);
        self.started = Instant::now();
        match self.last {
            Some(Frame::Flower(t)) => t,
            _ => 1.,
        }
    }

    pub fn cancel(&mut self) -> bool {
        if matches!(self.state, State::Menu) {
            log_event!("MENU cancelled");
        }
        match self.state {
            State::Working { .. } | State::Closing(_) => true,
            State::Menu if self.wheel.animate => {
                self.state = State::Closing(self.begin_exit());
                true
            }
            _ => false,
        }
    }

    pub fn select(&mut self, point: POINT) -> Result<bool> {
        if !matches!(self.state, State::Menu) {
            return Ok(true);
        }
        let (x, y) = self.local(point);
        if self.wheel.select_tab(x, y, Instant::now()) {
            // Releasing the shortcut on a tab leaves a click-driven menu.
            self.held = self.held && held(self.prefs);
            self.last = None;
            return Ok(true);
        }
        let Some((target, preset)) = self.wheel.hit(x, y) else {
            return Ok(self.cancel());
        };
        log_event!("MENU selected {} preset={preset}", target.name());
        let (tx, result) = channel();
        let progress = Arc::new(Mutex::new(Progress::default()));
        let worker = progress.clone();
        let path = self.path.clone();
        let tools = self.tools.clone();
        let replace = self.prefs.replace_original;
        self.state = State::Working {
            from: self.begin_exit(),
            progress,
            label: format!("{} → {}", self.wheel.source.name(), target.name()),
            result,
        };
        // Start encoding immediately, independently of the closing animation.
        thread::spawn(move || {
            let _ = tx.send(Apartment::mta().and_then(|_apt| {
                convert::run(&tools, &path, target, preset, replace, |mut v| {
                    v.percent = v.percent.min(99);
                    *worker.lock().unwrap() = v;
                })
            }));
        });
        Ok(true)
    }

    pub fn tick(&mut self, point: POINT) -> Result<bool> {
        let now = Instant::now();
        let elapsed = now.duration_since(self.started);
        let animate = self.wheel.animate;
        let frame = match &self.state {
            State::Menu => {
                if down(VK_ESCAPE.0.into()) || down(VK_RBUTTON.0.into()) {
                    return Ok(self.cancel());
                }
                if self.held && !held(self.prefs) {
                    if (point.x - self.origin.x).abs() < 5 && (point.y - self.origin.y).abs() < 5 {
                        return Ok(self.cancel());
                    }
                    return self.select(point);
                }
                let (x, y) = self.local(point);
                if self.wheel.hover(x, y, now) {
                    self.last = None;
                }
                if let Ok(img) = self.loading.try_recv() {
                    self.thumbnail = Some(img);
                    self.last = None;
                }
                Frame::Flower(opening(elapsed, animate))
            }
            State::Closing(from) => {
                let reveal = closing(*from, elapsed, animate);
                if reveal <= 0. {
                    return Ok(false);
                }
                Frame::Flower(reveal)
            }
            State::Working {
                from,
                progress,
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
                    );
                    if let Some(msg) = output.warning {
                        crate::app::warn(&msg);
                    }
                    self.started = Instant::now();
                    done(Duration::ZERO, animate).unwrap()
                }
                Err(TryRecvError::Disconnected) => anyhow::bail!("Поток конвертации завершился."),
                Err(TryRecvError::Empty) => {
                    working(*from, elapsed, *progress.lock().unwrap(), animate)
                }
            },
            State::Done(_) => {
                let Some(frame) = done(elapsed, animate) else {
                    return Ok(false);
                };
                frame
            }
        };
        self.present(frame)?;
        Ok(true)
    }
}
impl Drop for Overlay {
    fn drop(&mut self) {
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
        self.ignore_mouse(false);
    }
}

#[test]
fn transition_timing() {
    let ms = Duration::from_millis;
    assert!(opening(ms(0), true) < opening(ms(85), true));
    assert_eq!(opening(ms(170), true), 1.);
    assert_eq!(opening(ms(0), false), 1.);
    assert_eq!(closing(0.5, ms(0), true), 0.5);
    assert_eq!(closing(1., ms(120), true), 0.);
    assert_eq!(working(1., ms(299), 5.into(), true), Frame::Blank);
    assert_eq!(
        working(1., ms(450), 42.into(), true),
        Frame::Status {
            value: 42.into(),
            reveal: 1.,
            opacity: 1.
        }
    );
    assert_eq!(
        done(ms(90), true),
        Some(Frame::Status {
            value: 100.into(),
            reveal: 0.5,
            opacity: 1.
        })
    );
    assert!(done(ms(1550), true).is_some());
    assert!(done(ms(1650), true).is_none());
    assert!(done(ms(1500), false).is_none());
}

use crate::{
    canvas::inside,
    overlay::{self, Overlay},
    prefs::{self, Effects, Prefs, Theme},
    shell,
    view::*,
    Apartment,
};
use anyhow::{ensure, Result};
use std::{
    path::PathBuf,
    sync::mpsc::{channel, Receiver, TryRecvError},
    time::{Duration, Instant},
};
use windows::{
    core::{w, HSTRING, PCWSTR},
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{HiDpi::*, Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
    },
};

mod backdrop;
mod pacing;
#[cfg(test)]
mod tests;
mod transition;
use pacing::FrameClock;
use transition::{Destination, Slide};
const CLASS: PCWSTR = w!("Bloom.Rust.Settings");
const TRAY: u32 = WM_APP + 10;
const TRAY_CLICK: u32 = WM_APP + 11;
const CLOSE_WINDOW: u32 = WM_APP + 12;
const REFRESH: u32 = WM_APP + 13;
const SHOW: u32 = WM_APP + 14;
const LOST_FOCUS: u32 = WM_APP + 15;
const RESTORE_TRAY: u32 = WM_APP + 16;
static TASKBAR: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
const TICK: usize = 1;
const PREVIEW: usize = 2;
const PROBE: usize = 3;
const MINIMIZE: u32 = WM_APP + 17;
const RESTORED: u32 = WM_APP + 18;
const FRAME: u32 = WM_APP + 19;
const PROBE_READY: u32 = WM_APP + 20;
const WM_MOUSELEAVE: u32 = 0x02a3;

pub fn warn(text: &str) {
    log_event!("WARNING {text}");
    unsafe {
        MessageBoxW(
            None,
            &HSTRING::from(text),
            w!("Bloom"),
            MB_OK | MB_ICONWARNING | MB_SETFOREGROUND,
        );
    }
}

fn cursor() -> POINT {
    let mut p = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut p);
    }
    p
}
pub fn screen(point: POINT) -> (RECT, f32) {
    unsafe {
        let monitor = MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let _ = GetMonitorInfoW(monitor, &mut info);
        let (mut x, mut y) = (96, 96);
        let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut x, &mut y);
        (info.rcWork, x as f32 / 96.)
    }
}

// Forward sent messages to the main queue. No mutable Rust state is borrowed
// by Win32 callbacks while dialogs or system move/resize loops are running.
unsafe extern "system" fn procedure(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let event = match msg {
        WM_CLOSE => CLOSE_WINDOW,
        WM_SYSCOMMAND if wp.0 as u32 & 0xfff0 == SC_MINIMIZE => MINIMIZE,
        WM_SIZE if wp.0 as u32 == SIZE_RESTORED => {
            let _ = PostMessageW(Some(hwnd), RESTORED, wp, lp);
            return DefWindowProcW(hwnd, msg, wp, lp);
        }
        TRAY => TRAY_CLICK,
        n if n >= 0xc000 && n == TASKBAR.load(std::sync::atomic::Ordering::Relaxed) => RESTORE_TRAY,
        WM_ACTIVATE if wp.0 & 0xffff == 0 => LOST_FOCUS,
        WM_DPICHANGED | WM_SETTINGCHANGE | WM_EXITSIZEMOVE => REFRESH,
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    };
    let _ = PostMessageW(Some(hwnd), event, wp, lp);
    LRESULT(0)
}

fn window(instance: HINSTANCE, icon: HICON, overlay: bool) -> Result<HWND> {
    unsafe {
        let name = if overlay {
            w!("Bloom.Rust.Wheel")
        } else {
            CLASS
        };
        let class = WNDCLASSW {
            lpfnWndProc: Some(procedure),
            hInstance: instance,
            hIcon: icon,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: name,
            ..Default::default()
        };
        ensure!(
            RegisterClassW(&class) != 0,
            "Не удалось зарегистрировать окно."
        );
        let (ex, style) = if overlay {
            (WS_EX_TOOLWINDOW | WS_EX_TOPMOST, WS_POPUP)
        } else {
            (WS_EX_APPWINDOW, WS_POPUP | WS_MINIMIZEBOX | WS_SYSMENU)
        };
        Ok(CreateWindowExW(
            ex | WS_EX_LAYERED,
            name,
            w!("Bloom"),
            style,
            0,
            0,
            1,
            1,
            None,
            None,
            Some(instance),
            None,
        )?)
    }
}

struct Tray(NOTIFYICONDATAW);
impl Tray {
    fn new(hwnd: HWND, icon: HICON) -> Result<Self> {
        let mut data = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            uFlags: NIF_ICON | NIF_TIP | NIF_MESSAGE,
            uCallbackMessage: TRAY,
            hIcon: icon,
            ..Default::default()
        };
        for (slot, c) in data.szTip.iter_mut().zip("Bloom · Rust".encode_utf16()) {
            *slot = c;
        }
        ensure!(
            unsafe { Shell_NotifyIconW(NIM_ADD, &data).as_bool() },
            "Не удалось добавить значок в трей."
        );
        Ok(Self(data))
    }
    fn menu(&self, effects: Effects) -> Result<i32> {
        unsafe {
            let hwnd = self.0.hWnd;
            let menu = CreatePopupMenu()?;
            let result = (|| -> Result<i32> {
                AppendMenuW(menu, MF_STRING, 1, w!("Настройки"))?;
                AppendMenuW(menu, MF_STRING, 2, w!("Выбрать файл…"))?;
                let modes = CreatePopupMenu()?;
                if let Err(e) = AppendMenuW(menu, MF_POPUP, modes.0 as usize, w!("Эффекты"))
                {
                    let _ = DestroyMenu(modes);
                    return Err(e.into());
                }
                // DestroyMenu on the parent now owns the submenu as well.
                let auto = if Effects::Auto.lite() {
                    w!("Авто (лёгкие)")
                } else {
                    w!("Авто (полные)")
                };
                for (id, mode, label) in [
                    (5, Effects::Auto, auto),
                    (6, Effects::Full, w!("Полные")),
                    (7, Effects::Lite, w!("Лёгкие")),
                ] {
                    let check = if mode == effects {
                        MF_CHECKED
                    } else {
                        MF_UNCHECKED
                    };
                    AppendMenuW(modes, MF_STRING | check, id, label)?;
                }
                AppendMenuW(menu, MF_STRING, 4, w!("Открыть папку логов"))?;
                AppendMenuW(menu, MF_SEPARATOR, 0, None)?;
                AppendMenuW(menu, MF_STRING, 3, w!("Выход"))?;
                let _ = SetForegroundWindow(hwnd);
                let p = cursor();
                Ok(TrackPopupMenu(
                    menu,
                    TPM_RETURNCMD | TPM_RIGHTBUTTON,
                    p.x,
                    p.y,
                    None,
                    hwnd,
                    None,
                )
                .0)
            })();
            let _ = DestroyMenu(menu);
            let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
            result
        }
    }
}
impl Drop for Tray {
    fn drop(&mut self) {
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &self.0);
        }
    }
}

struct Probe {
    point: POINT,
    started: Instant,
    receiver: Receiver<Option<PathBuf>>,
}
struct App {
    tools: crate::media::Tools,
    hwnd: HWND,
    popup: HWND,
    tray: Tray,
    settings: Settings,
    scale: f32,
    placed: bool,
    minimized: bool,
    slide: Option<Slide>,
    settings_canvas: Option<SettingsFrame>,
    backdrop: backdrop::Backdrop,
    demo_start: Option<Instant>,
    dragging: bool,
    key_id: i32,
    probe: Option<Probe>,
    overlay: Option<Overlay>,
}
impl App {
    fn register(&mut self, p: Prefs) -> Result<()> {
        log_event!("HOTKEY registering {}", p.shortcut());
        let next = if self.key_id == 10 { 11 } else { 10 };
        let mut mods = MOD_NOREPEAT | MOD_ALT;
        if p.use_control {
            mods |= MOD_CONTROL;
        }
        unsafe {
            ensure!(
                RegisterHotKey(Some(self.hwnd), next, mods, p.hotkey as u32).is_ok(),
                "Сочетание {} уже занято. Выберите другое в настройках.",
                p.shortcut()
            );
            if self.key_id != 0 {
                let _ = UnregisterHotKey(Some(self.hwnd), self.key_id);
            }
        }
        self.key_id = next;
        log_event!("HOTKEY registered {}", p.shortcut());
        Ok(())
    }
    fn position(&self) -> POINT {
        let mut rect = RECT::default();
        unsafe {
            let _ = GetWindowRect(self.hwnd, &mut rect);
        }
        POINT {
            x: rect.left,
            y: rect.top,
        }
    }
    fn timer(&self, id: usize, ms: u32) {
        unsafe {
            if ms == 0 {
                let _ = KillTimer(Some(self.hwnd), id);
            } else {
                SetTimer(Some(self.hwnd), id, ms, None);
            }
        }
    }
    fn layout(&mut self) -> Result<(SettingsFrame, POINT)> {
        let mut pos = self.position();
        let point = if self.placed {
            POINT {
                x: pos.x + (WIDTH * 0.5 * self.scale) as i32,
                y: pos.y + (HEIGHT * 0.5 * self.scale) as i32,
            }
        } else {
            cursor()
        };
        let (area, dpi) = screen(point);
        let (w, h) = (area.right - area.left, area.bottom - area.top);
        let scale = dpi.min(w as f32 / WIDTH).min(h as f32 / HEIGHT).max(0.5);
        let reuse = self.settings_canvas.take().filter(|_| self.scale == scale);
        self.scale = scale;
        let layout_changed = reuse.is_none();
        if layout_changed {
            self.settings.translucent =
                self.backdrop
                    .prepare(self.hwnd, scale, self.settings.prefs.effects.lite());
        }
        let frame = self.settings.render(scale, reuse)?;
        let (dx, dy) = (
            (w - frame.canvas.width as i32).max(0),
            (h - frame.canvas.height as i32).max(0),
        );
        if !self.placed {
            pos = POINT {
                x: area.left + dx / 2,
                y: area.top + dy / 2,
            };
            self.placed = true;
        }
        pos.x = pos.x.clamp(area.left, area.left + dx);
        pos.y = pos.y.clamp(area.top, area.top + dy);
        if self.settings.translucent && layout_changed {
            frame.canvas.present_mask(self.hwnd, pos)?;
        }
        Ok((frame, pos))
    }
    fn draw(&mut self) -> Result<()> {
        let (frame, pos) = self.layout()?;
        self.backdrop
            .present(self.hwnd, &frame.canvas, pos, 1., 1.)?;
        self.settings_canvas = Some(frame);
        Ok(())
    }
    fn cancel_menu(&mut self) {
        if let Some(menu) = &mut self.overlay {
            if !menu.cancel() {
                self.close_menu();
            }
        }
    }
    fn close_menu(&mut self) {
        log_event!("MENU closed");
        self.timer(TICK, 0);
        self.overlay = None;
    }
    fn open(&mut self, path: PathBuf, point: POINT, held: bool) -> Result<()> {
        if self.overlay.is_none() {
            log_event!("MENU open file={} held={held}", path.display());
            self.overlay = Some(Overlay::new(
                self.tools.clone(),
                self.popup,
                path,
                self.settings.prefs,
                point,
                held,
            )?);
            self.timer(TICK, 16);
        }
        Ok(())
    }
    fn pick(&mut self) -> Result<()> {
        if self.overlay.is_none() {
            log_event!("PICK dialog opened");
            if let Some(path) = shell::pick(self.hwnd)? {
                self.open(path, cursor(), false)?;
            } else {
                log_event!("PICK cancelled");
            }
        }
        Ok(())
    }
    fn probe(&mut self) {
        log_event!("HOTKEY pressed busy={}", self.busy());
        if self.probe.is_some() || self.overlay.is_some() || self.settings.recording {
            return;
        }
        let point = cursor();
        let (tx, receiver) = channel();
        let window = self.hwnd.0 as usize;
        std::thread::spawn(move || {
            if tx.send(shell::hovered(point)).is_ok() {
                // Wake the UI as soon as the path is available instead of
                // quantizing every Alt+Q to the low-priority polling timer.
                unsafe {
                    let _ = PostMessageW(
                        Some(HWND(window as *mut _)),
                        PROBE_READY,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
            }
        });
        self.probe = Some(Probe {
            point,
            receiver,
            started: Instant::now(),
        });
        self.timer(PROBE, 500);
    }
    fn check_probe(&mut self) -> Result<()> {
        let Some(probe) = self.probe.as_ref() else {
            return Ok(());
        };
        let found = match probe.receiver.try_recv() {
            Err(TryRecvError::Empty) => return Ok(()),
            Ok(file) => file,
            Err(_) => None,
        };
        let point = probe.point;
        let timely = probe.started.elapsed() < Duration::from_millis(1400);
        log_event!(
            "SHELL lookup found={} elapsed={:?} timely={timely}",
            found.is_some(),
            probe.started.elapsed()
        );
        self.probe = None;
        self.timer(PROBE, 0);
        if timely && self.overlay.is_none() {
            if let Some(file) = found {
                self.open(file, point, overlay::held(self.settings.prefs))?;
            } else {
                warn("Наведите курсор на файл в Проводнике или на рабочем столе. Если имена совпадают, включите показ расширений.");
            }
        }
        Ok(())
    }
    fn local(&self) -> (f32, f32) {
        let pos = self.position();
        let p = cursor();
        self.slide_coords(
            (p.x - pos.x) as f32 / self.scale,
            (p.y - pos.y) as f32 / self.scale,
        )
    }
    fn slider(&mut self, x: f32) -> Result<()> {
        let value = scale_at(x);
        if self.settings.prefs.scale != value {
            self.settings.prefs.scale = value;
            self.draw()?;
        }
        Ok(())
    }
    fn draw_preview(&mut self) -> Result<()> {
        let Some(frame) = &self.settings_canvas else {
            return self.draw();
        };
        let area = self.settings.render_preview(frame)?;
        let (hwnd, pos) = self.backdrop.foreground(self.hwnd, self.position());
        frame.canvas.present_patch(hwnd, pos, area)
    }
    fn preview(&mut self) -> Result<()> {
        if self.slide.is_some() {
            return Ok(());
        }
        let now = Instant::now();
        if let Some(start) = self.demo_start {
            let t = crate::motion::fraction(now.duration_since(start), 180);
            self.settings.demo_progress = if self.settings.demo == 2 {
                t
            } else {
                crate::motion::out(t)
            };
            if t >= 1. {
                self.demo_start = None;
                self.timer(PREVIEW, 0);
            }
            return self.draw_preview();
        }
        if self.settings.demo != 0 {
            self.timer(PREVIEW, 0);
            return Ok(());
        }
        let (x, y) = self.local();
        let s = self.settings.prefs.scale as f32 / 100.;
        let (x, y) = ((x - CENTER.0) / s, (y - CENTER.1) / s);
        let wheel = &mut self.settings.wheel;
        let changed = wheel.hover(x, y, Instant::now());
        let needs_timeout = wheel.active.is_some_and(|f| f.options().is_some())
            && (!wheel.options || wheel.hit(x, y).is_none());
        let delay = if needs_timeout && !wheel.moving() {
            60
        } else {
            0
        };
        self.timer(PREVIEW, delay);
        if changed {
            self.draw_preview()?;
        }
        Ok(())
    }
    fn click(&mut self) -> Result<()> {
        let (x, y) = self.local();
        let hit = |b| inside(b, x, y);
        let mut p = self.settings.prefs;
        self.settings.recording = false;
        if hit(CLOSE) {
            return self.hide(Destination::Tray);
        }
        if hit(MIN) {
            return self.hide(Destination::Taskbar);
        }
        self.finish_opening()?;
        if hit(PICK) {
            return self.pick();
        }
        if hit(HEADER) {
            self.backdrop.pointer(self.hwnd, None);
            unsafe {
                SendMessageW(
                    self.hwnd,
                    WM_NCLBUTTONDOWN,
                    Some(WPARAM(HTCAPTION as usize)),
                    None,
                );
            }
            return Ok(());
        }
        if hit(THEME) {
            p.theme = [Theme::System, Theme::Light, Theme::Dark][segment_at(THEME, x, 3)];
        } else if hit(SAVE) {
            p.replace_original = segment_at(SAVE, x, 2) == 1;
        } else if hit(DEMO) {
            self.settings.demo = segment_at(DEMO, x, 3);
            log_event!("SETTINGS preview={}", self.settings.demo);
            self.settings.reset_wheel();
            if self.settings.wheel.animate {
                self.demo_start = Some(Instant::now());
                self.settings.demo_progress = 0.;
            } else {
                self.demo_start = None;
                self.settings.demo_progress = 1.;
            }
            self.timer(PREVIEW, 0);
        } else if hit(KEY) {
            self.settings.recording = true;
        } else if hit(RESET) {
            p.scale = 100;
        } else if hit(SLIDER) {
            self.dragging = true;
            unsafe {
                let _ = SetCapture(self.hwnd);
            }
            return self.slider(x);
        } else if hit(STARTUP) {
            prefs::set_startup(!self.settings.startup)?;
            self.settings.startup = prefs::startup();
        }
        if p != self.settings.prefs {
            p.save()?;
            self.settings.prefs = p;
        }
        self.draw()
    }
    fn key(&mut self, k: u32) -> Result<()> {
        if self.overlay.is_some() {
            if k == VK_ESCAPE.0 as u32 && !self.busy() {
                self.cancel_menu();
            }
            return Ok(());
        }
        if k == VK_ESCAPE.0 as u32 {
            if self.settings.recording {
                self.settings.recording = false;
                self.draw()?;
            } else {
                self.hide(Destination::Tray)?;
            }
        } else if self.settings.recording && (65..=90).contains(&k) {
            self.settings.recording = false;
            let p = Prefs {
                hotkey: k as u8 as char,
                use_control: overlay::down(VK_CONTROL.0.into()),
                ..self.settings.prefs
            };
            if p != self.settings.prefs || self.key_id == 0 {
                if let Err(e) = self.register(p) {
                    self.draw()?;
                    return Err(e);
                }
                self.settings.prefs = p;
                p.save()?;
            }
            self.draw()?;
        } else if !self.settings.recording && [VK_LEFT.0 as u32, VK_RIGHT.0 as u32].contains(&k) {
            let delta = if k == VK_LEFT.0 as u32 { -5 } else { 5 };
            let p = &mut self.settings.prefs;
            p.scale = (p.scale + delta).clamp(75, 150);
            p.save()?;
            self.draw()?;
        }
        Ok(())
    }
    fn busy(&self) -> bool {
        self.overlay.as_ref().is_some_and(Overlay::busy)
    }
    fn next_message(&self, clock: &mut FrameClock) -> Result<Option<MSG>> {
        let target = if self.overlay.as_ref().is_some_and(Overlay::animating) {
            Some(self.popup)
        } else if self.slide.is_some() || self.demo_start.is_some() || self.settings.wheel.moving()
        {
            Some(self.hwnd)
        } else {
            None
        };
        clock.next(target)
    }
    fn tick_menu(&mut self) -> Result<()> {
        if let Some(menu) = &mut self.overlay {
            match menu.tick(cursor()) {
                Ok(true) => {}
                Ok(false) => self.close_menu(),
                Err(e) => {
                    self.close_menu();
                    return Err(e);
                }
            }
        }
        Ok(())
    }
    fn event(&mut self, msg: &MSG) -> Result<()> {
        let hwnd = msg.hwnd;
        let key = msg.wParam.0;
        match msg.message {
            FRAME => {
                if self.overlay.as_ref().is_some_and(Overlay::animating) {
                    self.tick_menu()?;
                }
                if self.slide.is_some() {
                    self.slide_tick(Instant::now())?;
                } else if self.demo_start.is_some() || self.settings.wheel.moving() {
                    self.preview()?;
                }
            }
            PROBE_READY if hwnd == self.hwnd => self.check_probe()?,
            SHOW => self.show()?,
            MINIMIZE if hwnd == self.hwnd => self.hide(Destination::Taskbar)?,
            RESTORED
                if hwnd == self.hwnd
                    && self.minimized
                    && unsafe { IsWindowVisible(hwnd).as_bool() && !IsIconic(hwnd).as_bool() } =>
            {
                self.show()?
            }
            RESTORE_TRAY if hwnd == self.hwnd => unsafe {
                let _ = Shell_NotifyIconW(NIM_ADD, &self.tray.0);
            },
            REFRESH if hwnd == self.hwnd => self.refresh_settings()?,
            TRAY_CLICK => {
                let command = match msg.lParam.0 as u32 {
                    WM_LBUTTONUP => 1,
                    WM_RBUTTONUP => self.tray.menu(self.settings.prefs.effects)?,
                    _ => 0,
                };
                if command != 0 {
                    log_event!("TRAY command={command}");
                }
                match command {
                    1 => self.show()?,
                    2 => self.pick()?,
                    3 if self.busy() => warn("Дождитесь завершения конвертации."),
                    3 => unsafe { PostQuitMessage(0) },
                    4 => crate::logging::open_folder()?,
                    5..=7 => {
                        let effects =
                            [Effects::Auto, Effects::Full, Effects::Lite][(command - 5) as usize];
                        if effects != self.settings.prefs.effects {
                            let prefs = Prefs {
                                effects,
                                ..self.settings.prefs
                            };
                            prefs.save()?;
                            self.settings.prefs = prefs;
                            self.refresh_settings()?;
                        }
                    }
                    _ => {}
                }
            }
            WM_HOTKEY if key == self.key_id as usize => self.probe(),
            WM_TIMER if hwnd == self.hwnd => match key {
                PROBE => self.check_probe()?,
                TICK if !self.overlay.as_ref().is_some_and(Overlay::animating) => {
                    self.tick_menu()?
                }
                PREVIEW => self.preview()?,
                _ => {}
            },
            CLOSE_WINDOW if hwnd == self.hwnd => self.hide(Destination::Tray)?,
            LOST_FOCUS if hwnd == self.popup && !self.busy() => self.close_menu(),
            CLOSE_WINDOW | WM_RBUTTONUP if hwnd == self.popup && !self.busy() => self.cancel_menu(),
            WM_LBUTTONUP if hwnd == self.popup => {
                if let Some(menu) = &mut self.overlay {
                    if !menu.select(cursor())? {
                        self.close_menu();
                    }
                }
            }
            WM_KEYDOWN | WM_SYSKEYDOWN
                if key == 27 || self.settings.recording || msg.message == WM_KEYDOWN =>
            {
                self.key(key as u32)?
            }
            WM_LBUTTONDOWN if hwnd == self.hwnd => self.click()?,
            WM_LBUTTONUP if self.dragging => {
                self.dragging = false;
                unsafe {
                    let _ = ReleaseCapture();
                }
                self.settings.prefs.save()?;
            }
            WM_MOUSELEAVE if hwnd == self.hwnd => self.backdrop.pointer(hwnd, None),
            WM_MOUSEMOVE if hwnd == self.hwnd => {
                let point = POINT {
                    x: msg.lParam.0 as i16 as i32,
                    y: (msg.lParam.0 >> 16) as i16 as i32,
                };
                self.backdrop.pointer(hwnd, Some(point));
                if self.dragging {
                    self.slider(self.local().0)?;
                } else if self.settings.demo == 0
                    && self.demo_start.is_none()
                    && !self.settings.wheel.moving()
                    && (self.settings.wheel.active.is_some()
                        || inside(
                            self.settings.preview_area(),
                            point.x as f32 / self.scale,
                            point.y as f32 / self.scale,
                        ))
                {
                    self.preview()?;
                }
            }
            _ => unsafe {
                let _ = TranslateMessage(msg);
                DispatchMessageW(msg);
            },
        }
        Ok(())
    }
}

pub fn run() -> Result<()> {
    let _apt = Apartment::sta()?;
    let silent = std::env::args_os().any(|a| a == "--tray");
    log_event!("APP tray={silent}");
    unsafe {
        if let Ok(existing) = FindWindowW(CLASS, None) {
            log_event!("APP existing instance found");
            if !silent {
                PostMessageW(Some(existing), SHOW, WPARAM(0), LPARAM(0))?;
            }
            return Ok(());
        }
        let instance = HINSTANCE(GetModuleHandleW(None)?.0);
        let icon = LoadIconW(Some(instance), PCWSTR(std::ptr::without_provenance(1)))?;
        let hwnd = window(instance, icon, false)?;
        let popup = window(instance, icon, true)?;
        let prefs = Prefs::load().unwrap_or_else(|e| {
            warn(&format!("Не удалось прочитать настройки. {e}"));
            Prefs::default()
        });
        log_event!("SETTINGS loaded={prefs:?} startup={}", prefs::startup());
        TASKBAR.store(
            RegisterWindowMessageW(w!("TaskbarCreated")),
            std::sync::atomic::Ordering::Relaxed,
        );
        let mut app = App {
            tools: Default::default(),
            hwnd,
            popup,
            tray: Tray::new(hwnd, icon)?,
            settings: Settings::new(prefs),
            scale: 1.,
            placed: false,
            minimized: false,
            slide: None,
            settings_canvas: None,
            backdrop: Default::default(),
            demo_start: None,
            dragging: false,
            key_id: 0,
            probe: None,
            overlay: None,
        };
        let registered = app.register(prefs);
        if !silent {
            app.show()?;
        }
        if let Err(e) = registered {
            warn(&e.to_string());
        }
        let mut clock = FrameClock::new();
        while let Some(msg) = app.next_message(&mut clock)? {
            if let Err(e) = app.event(&msg) {
                warn(&format!("{e:#}"));
            }
        }
        if app.key_id != 0 {
            let _ = UnregisterHotKey(Some(hwnd), app.key_id);
        }
        drop(app);
        DestroyWindow(popup)?;
        DestroyWindow(hwnd)?;
    }
    Ok(())
}

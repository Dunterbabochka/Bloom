use super::*;
use crate::motion;
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap;

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Destination {
    Visible,
    Tray,
    Taskbar,
}

#[derive(Clone, Copy)]
struct Pose {
    scale: f32,
    opacity: f32,
}

impl Destination {
    fn pose(self) -> Pose {
        match self {
            Self::Visible => Pose {
                scale: 1.,
                opacity: 1.,
            },
            Self::Tray => Pose {
                scale: 0.82,
                opacity: 0.,
            },
            Self::Taskbar => Pose {
                scale: 0.56,
                opacity: 0.,
            },
        }
    }
}

pub(super) struct Slide {
    frame: SettingsFrame,
    image: ID2D1Bitmap,
    from: Pose,
    current: Pose,
    destination: Destination,
    started: Instant,
}

impl Slide {
    fn new(frame: SettingsFrame, source: Destination, destination: Destination) -> Result<Self> {
        let image = frame.canvas.snapshot()?;
        Ok(Self {
            frame,
            image,
            current: source.pose(),
            from: source.pose(),
            destination,
            started: Instant::now(),
        })
    }
    fn redirect(&mut self, destination: Destination) {
        if self.destination != destination {
            self.destination = destination;
            self.from = self.current;
            self.started = Instant::now();
        }
    }
    fn update(
        &mut self,
        now: Instant,
        hwnd: HWND,
        pos: POINT,
        backdrop: &backdrop::Backdrop,
    ) -> Result<bool> {
        let opening = self.destination == Destination::Visible;
        let t = motion::fraction(
            now.saturating_duration_since(self.started),
            if opening { 205 } else { 175 },
        );
        let travel = if opening { motion::out(t) } else { t * t };
        let end = self.destination.pose();
        let lerp = |a: f32, b: f32| a + (b - a) * travel;
        let scale = lerp(self.from.scale, end.scale);
        let opacity = lerp(self.from.opacity, end.opacity);
        // Keep the bottom edge anchored; do not resize the native window.
        self.frame
            .canvas
            .draw_snapshot(&self.image, scale, (1. - scale) * 0.5, opacity)?;
        backdrop.present(hwnd, &self.frame.canvas, pos, scale, opacity)?;
        self.current = Pose { scale, opacity };
        Ok(t >= 1.)
    }
}

impl App {
    fn finish_slide(&mut self, destination: Destination) {
        // A visible settings window can reuse its buffers for the preview
        // and for closing. Release them entirely in the tray or minimized.
        let slide = self.slide.take();
        if destination == Destination::Visible {
            if let Some(slide) = slide {
                self.settings_canvas = Some(slide.frame);
            }
        } else {
            self.backdrop.clear();
            self.settings_canvas = None;
        }
        unsafe {
            match destination {
                Destination::Visible => {}
                Destination::Taskbar => {
                    self.minimized = true;
                    let _ = ShowWindow(self.hwnd, SW_MINIMIZE);
                }
                Destination::Tray => {
                    let _ = ShowWindow(self.hwnd, SW_HIDE);
                }
            }
        }
    }

    pub(super) fn slide_tick(&mut self, now: Instant) -> Result<()> {
        let pos = self.position();
        if let Some(slide) = self.slide.as_mut() {
            let dest = slide.destination;
            match slide.update(now, self.hwnd, pos, &self.backdrop) {
                Ok(true) => self.finish_slide(dest),
                Ok(false) => {}
                Err(e) => {
                    self.finish_slide(dest);
                    if dest == Destination::Visible {
                        self.settings_canvas = None;
                        self.draw()?;
                    }
                    return Err(e);
                }
            }
        }
        Ok(())
    }

    fn reset_preview(&mut self) {
        self.timer(PREVIEW, 0);
        self.demo_start = None;
        self.settings.demo_progress = 1.;
        self.settings.reset_wheel();
    }

    pub(super) fn refresh_settings(&mut self) -> Result<()> {
        if !unsafe { IsWindowVisible(self.hwnd).as_bool() && !IsIconic(self.hwnd).as_bool() } {
            return Ok(());
        }
        // A hidden window releases its scene anyway. Settle an opening
        // before switching surfaces so the old frame can't overwrite them.
        if let Some(slide) = &self.slide {
            if slide.destination != Destination::Visible {
                return Ok(());
            }
            self.finish_slide(Destination::Visible);
        }
        self.reset_preview();
        self.settings_canvas = None;
        self.draw()
    }

    fn transition(&mut self, source: Destination, dest: Destination) -> Result<()> {
        log_event!("WINDOW {source:?} -> {dest:?}");
        self.reset_preview();
        if self.settings.prefs.effects.lite()
            || !motion::windows_enabled()
            || source == dest && self.slide.is_none()
        {
            self.finish_slide(dest);
            if dest == Destination::Visible {
                self.draw()?;
            }
            return Ok(());
        }
        if let Some(slide) = &mut self.slide {
            slide.redirect(dest);
        } else {
            let (frame, pos) = match self.settings_canvas.take() {
                Some(canvas) if source == Destination::Visible => (canvas, self.position()),
                _ => self.layout()?,
            };
            let mut slide = Slide::new(frame, source, dest)?;
            slide.update(slide.started, self.hwnd, pos, &self.backdrop)?;
            self.slide = Some(slide);
        }
        Ok(())
    }

    pub(super) fn show(&mut self) -> Result<()> {
        self.settings.startup = prefs::startup();
        unsafe {
            let source = if IsIconic(self.hwnd).as_bool() || self.minimized {
                self.minimized = false;
                if IsIconic(self.hwnd).as_bool() {
                    let _ = ShowWindow(self.hwnd, SW_RESTORE);
                }
                Destination::Taskbar
            } else if IsWindowVisible(self.hwnd).as_bool() {
                Destination::Visible
            } else {
                Destination::Tray
            };
            self.transition(source, Destination::Visible)?;
            let _ = ShowWindow(self.hwnd, SW_SHOW);
            let _ = SetForegroundWindow(self.hwnd);
            // ShowWindow can take several refresh intervals on a cold open.
            if source != Destination::Visible {
                if let Some(slide) = self.slide.as_mut() {
                    slide.started = Instant::now();
                }
            }
        }
        Ok(())
    }

    pub(super) fn hide(&mut self, dest: Destination) -> Result<()> {
        self.settings.recording = false;
        if unsafe { IsIconic(self.hwnd).as_bool() }
            || !unsafe { IsWindowVisible(self.hwnd).as_bool() }
        {
            self.finish_slide(dest);
            return Ok(());
        }
        self.transition(Destination::Visible, dest)
    }

    pub(super) fn finish_opening(&mut self) -> Result<()> {
        if self.slide.is_some() {
            self.finish_slide(Destination::Visible);
            self.draw()?;
        }
        Ok(())
    }

    pub(super) fn slide_coords(&self, x: f32, y: f32) -> (f32, f32) {
        if let Some(slide) = &self.slide {
            let s = slide.current.scale;
            return (
                WIDTH * 0.5 + (x - WIDTH * 0.5) / s,
                HEIGHT + (y - HEIGHT) / s,
            );
        }
        (x, y)
    }
}

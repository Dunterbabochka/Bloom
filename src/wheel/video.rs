use std::time::{Duration, Instant};

const HOLD: Duration = Duration::from_secs(1);
const TAB_HOVER: Duration = Duration::from_millis(100);
const FLIP_MS: f32 = 285.;
const STAGGER_MS: f32 = 22.;
const TOTAL_MS: f32 = FLIP_MS + 5. * STAGGER_MS;

// Distances along the centre line of the curved switch, in logical pixels.
// Drawing and hit testing use the same circular arc and semicircular ends.
#[derive(Clone, Copy)]
pub struct ModeBar {
    pub center_y: f32,
}

impl ModeBar {
    pub const RADIUS: f32 = 210.;
    pub const END: f32 = 76.;
    pub const CAP: f32 = 14.5;
    pub const SPLIT: f32 = 12.;
    pub const LIFT: f32 = 48.;

    pub fn new(lift: f32) -> Self {
        Self {
            center_y: Self::RADIUS - 133. - Self::LIFT * lift,
        }
    }

    pub fn point(self, distance: f32, offset: f32) -> (f32, f32) {
        let (sin, cos) = (distance / Self::RADIUS).sin_cos();
        let r = Self::RADIUS + offset;
        (r * sin, self.center_y - r * cos)
    }

    pub fn hit(self, x: f32, y: f32) -> Option<bool> {
        let distance = (x.atan2(self.center_y - y) * Self::RADIUS).clamp(-Self::END, Self::END);
        let (cx, cy) = self.point(distance, 0.);
        ((cx - x).hypot(cy - y) <= Self::CAP).then_some(distance > Self::SPLIT)
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Dwell {
    Outside,
    Filling(Instant),
    Latched,
}

pub struct VideoMenu {
    dwell: Dwell,
    tab: Option<(bool, Instant)>,
    // 0 is conversion, 1 is compression. Keep the current position when
    // reversing so neither the slider nor the petals jump.
    travel: Option<(Instant, f32)>,
    pub position: f32,
    pub fill: f32,
    pub compression: bool,
    pub size: String,
}

fn size_label(bytes: u64) -> String {
    let (unit, divisor): (&str, u64) = match bytes {
        0..=999 => ("Б", 1),
        1_000..=999_999 => ("КБ", 1_000),
        1_000_000..=999_999_999 => ("МБ", 1_000_000),
        1_000_000_000..=999_999_999_999 => ("ГБ", 1_000_000_000),
        _ => ("ТБ", 1_000_000_000_000),
    };
    let n = bytes as f64 / divisor as f64;
    if n < 10. && n.fract() > 0.05 {
        format!("{n:.1} {unit}").replace('.', ",")
    } else {
        format!("{n:.0} {unit}")
    }
}

impl VideoMenu {
    pub const LABELS: [&'static str; 6] = ["Баланс", "HD", "Размер", "−65%", "−50%", "−25%"];
    pub const QUALITY: usize = 1;

    pub fn new(bytes: Option<u64>) -> Self {
        Self {
            dwell: Dwell::Outside,
            tab: None,
            travel: None,
            position: 0.,
            fill: 0.,
            compression: false,
            size: bytes.map(size_label).unwrap_or_default(),
        }
    }

    pub fn preview(&self) -> bool {
        self.compression || self.travel.is_some()
    }

    pub fn moving(&self) -> bool {
        self.travel.is_some() || matches!(self.dwell, Dwell::Filling(_))
    }

    pub fn switch(&mut self, compression: bool, now: Instant, animate: bool) {
        if self.compression != compression {
            self.compression = compression;
            if animate {
                self.travel = Some((now, self.position));
            } else {
                self.position = if compression { 1. } else { 0. };
                self.travel = None;
            }
        }
    }

    pub fn update(&mut self, inside: bool, tab: Option<bool>, now: Instant, animate: bool) -> bool {
        let before = (self.dwell, self.fill, self.position, self.compression);
        if !inside {
            self.dwell = Dwell::Outside;
        } else if self.dwell == Dwell::Outside {
            self.dwell = Dwell::Filling(now);
        }
        self.fill = 0.;
        if let Dwell::Filling(start) = self.dwell {
            let elapsed = now.saturating_duration_since(start);
            if elapsed >= HOLD {
                self.dwell = Dwell::Latched;
                self.switch(!self.compression, now, animate);
            } else {
                self.fill = elapsed.as_secs_f32() / HOLD.as_secs_f32();
            }
        }
        if self.tab.map(|(mode, _)| mode) != tab {
            self.tab = tab.map(|mode| (mode, now));
        }
        if let Some((mode, start)) = self.tab {
            if now.saturating_duration_since(start) >= TAB_HOVER {
                self.switch(mode, now, animate);
            }
        }
        if let Some((start, from)) = self.travel {
            let step = now.saturating_duration_since(start).as_secs_f32() * 1000. / TOTAL_MS;
            self.position = if self.compression {
                (from + step).min(1.)
            } else {
                (from - step).max(0.)
            };
            if self.position == if self.compression { 1. } else { 0. } {
                self.travel = None;
            } else if self.dwell == Dwell::Latched && step < 0.5 {
                self.fill = 1.;
            }
        }
        before != (self.dwell, self.fill, self.position, self.compression)
    }

    pub fn slide(&self) -> f32 {
        self.position * self.position * (3. - 2. * self.position)
    }

    // Signed width encodes both the opening angle and the visible side.
    pub fn face(&self, index: usize) -> f32 {
        let delay = ((index + 1) % 6) as f32 * STAGGER_MS;
        let t = ((self.position * TOTAL_MS - delay) / FLIP_MS).clamp(0., 1.);
        (t * std::f32::consts::PI).cos()
    }
}

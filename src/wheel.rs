use crate::{
    convert::Format,
    motion::{self, Hover},
};
use std::time::{Duration, Instant};

pub struct Wheel {
    pub source: Format,
    pub targets: Vec<Format>,
    pub active: Option<Format>,
    pub options: bool,
    pub preset: usize,
    pub animate: bool,
    petals: Vec<Hover>,
    strip: Hover,
    strip_format: Option<Format>,
    since: Instant,
    last_hit: Instant,
    last_tick: Instant,
}

// Leave space between the expanded petals and the option strip.
const STRIP_TOP: f32 = -149.;

// Keep both video options reachable without crossing a neighbouring petal.
#[derive(Clone, Copy)]
pub struct Strip {
    pub labels: &'static [&'static str],
    petal: usize,
}

impl Strip {
    pub fn button(self, index: usize) -> [f32; 4] {
        if self.labels.len() == 3 {
            return [-139. + 94. * index as f32, STRIP_TOP, 90., 32.];
        }
        let right = self.petal < 3;
        if matches!(self.petal, 1 | 4) {
            let x = if right { 78. } else { -148. };
            return [x, if index == 0 { -94. } else { 62. }, 70., 32.];
        }
        let x = if right { -45. } else { -139. };
        let y = if matches!(self.petal, 2 | 3) {
            117.
        } else {
            STRIP_TOP
        };
        [x + 94. * index as f32, y, 90., 32.]
    }

    fn backing(self) -> [f32; 4] {
        let [x, y, w, _] = self.button(0);
        if self.labels.len() == 2 && matches!(self.petal, 1 | 4) {
            return [x, y, w, 188.];
        }
        [
            x,
            if y < 0. { y } else { 75. },
            self.labels.len() as f32 * 94. - 4.,
            74.,
        ]
    }
}

pub fn direction(index: usize) -> (f32, f32) {
    let angle = -60. + index as f32 * 60.;
    let (y, x) = angle.to_radians().sin_cos();
    (x, y)
}

// Coordinates in a petal's unrotated 84 x 80 frame. Keep the seams
// neutral, including when one of the neighbours is still retracting.
fn in_petal(forward: f32, across: f32, expansion: f32) -> bool {
    let scale = 1. + 0.12 * expansion;
    let x = 42. + (forward - 63. - 6. * expansion) / scale;
    let y = across.abs() / scale;
    if !(1.0..=83.).contains(&x) {
        return false;
    }
    let width = if x < 14. {
        let t = ((x - 1.) / 13.).sqrt();
        20. * t - 3. * t * t
    } else if x < 48. {
        17. + (x - 14.) * 18. / 34.
    } else {
        // Outer cubic from (48,35) to (83,0) in Canvas::petal.
        let mut lo = 0.;
        let mut hi = 1.;
        for _ in 0..10 {
            let t = (lo + hi) * 0.5;
            if 48. + t * (63. - t * (21. + 7. * t)) < x {
                lo = t
            } else {
                hi = t
            }
        }
        let t = hi;
        (1. - t) * (35. + t * (68. - 16. * t))
    };
    y <= width
}

impl Wheel {
    pub fn new(source: Format) -> Self {
        let now = Instant::now();
        let targets = source.targets();
        Self {
            source,
            petals: vec![Hover::default(); targets.len()],
            targets,
            active: None,
            options: false,
            preset: 1,
            animate: motion::enabled(),
            strip: Hover::default(),
            strip_format: None,
            since: now,
            last_hit: now,
            last_tick: now,
        }
    }

    pub fn expansion(&self, i: usize) -> f32 {
        self.petals[i].amount()
    }

    pub fn strip(&self) -> Option<(Strip, f32)> {
        let f = self.strip_format?;
        let strip = Strip {
            labels: f.options()?,
            petal: self.targets.iter().position(|&target| target == f)?,
        };
        Some((strip, self.strip.amount()))
    }

    pub fn option_area(&self) -> Option<[f32; 4]> {
        if !self.options {
            return None;
        }
        Some(self.strip()?.0.backing())
    }

    pub fn hit(&self, x: f32, y: f32) -> Option<(Format, usize)> {
        if self.options {
            let (strip, _) = self.strip()?;
            for i in 0..strip.labels.len() {
                if crate::canvas::inside(strip.button(i), x, y) {
                    return Some((self.active?, i));
                }
            }
        }
        if !(24.0..=116.).contains(&x.hypot(y)) {
            return None;
        }
        self.targets.iter().enumerate().find_map(|(i, f)| {
            let (dx, dy) = direction(i);
            in_petal(x * dx + y * dy, y * dx - x * dy, self.expansion(i)).then_some((*f, 1))
        })
    }

    pub fn moving(&self) -> bool {
        self.strip.moving(self.options)
            || self
                .petals
                .iter()
                .zip(&self.targets)
                .any(|(petal, f)| petal.moving(self.active == Some(*f)))
    }

    pub fn hover(&mut self, x: f32, y: f32, now: Instant) -> bool {
        let before = (self.active, self.options, self.preset);
        let elapsed = now.saturating_duration_since(self.last_tick);
        self.last_tick = now;
        if let Some((f, preset)) = self.hit(x, y) {
            if self.active != Some(f) {
                self.since = now;
                self.active = Some(f);
                self.options = false;
            }
            self.last_hit = now;
            self.preset = preset;
            if now.duration_since(self.since) >= Duration::from_millis(350) && f.options().is_some()
            {
                if !self.options {
                    log_event!("MENU options {}", f.name());
                }
                self.options = true;
                self.strip_format = Some(f);
            }
        } else if x.hypot(y) < 24.
            || !self.options
            || now.duration_since(self.last_hit) >= Duration::from_millis(300)
        {
            self.active = None;
            self.options = false;
            self.preset = 1;
        }
        let mut changed = before != (self.active, self.options, self.preset);
        for (petal, &f) in self.petals.iter_mut().zip(&self.targets) {
            let active = self.active == Some(f);
            let dt = if active != (before.0 == Some(f)) {
                Duration::ZERO
            } else {
                elapsed
            };
            changed |= petal.advance(active, dt, self.animate);
        }
        changed |= self.strip.advance(
            self.options,
            if before.1 == self.options {
                elapsed
            } else {
                Duration::ZERO
            },
            self.animate,
        );
        if !self.options && self.strip.amount() == 0. {
            self.strip_format = None;
        }
        changed
    }
}

#[test]
fn petal_choices() {
    use Format::*;
    let mut wheel = Wheel::new(Jpg);
    let start = Instant::now();
    for source in [Jpg, Wav, Mp3, Opus, Mp4, Webm] {
        let menu = Wheel::new(source);
        assert_eq!(menu.targets.len(), 6);
        for (i, f) in menu.targets.iter().enumerate() {
            let (x, y) = direction(i);
            assert_eq!(menu.hit(x * 63., y * 63.), Some((*f, 1)));
        }
    }
    assert!(wheel.hover(32., -55., start));
    assert!(!wheel.options);
    wheel.hover(32., -55., start + Duration::from_millis(350));
    assert_eq!(wheel.hit(94., -125.), Some((Png, 2)));
    wheel.hover(0., 0., start + Duration::from_millis(400));
    assert_eq!(wheel.hit(94., -125.), None);
    for (source, x) in [(Wav, 32.), (Mp4, -32.)] {
        let mut menu = Wheel::new(source);
        let start = Instant::now();
        menu.hover(x, -55., start);
        menu.hover(x, -55., start + Duration::from_millis(350));
        assert_eq!(menu.hit(x, -55.), Some((Mp3, 1)));
        assert_eq!(menu.hit(94., -125.), Some((Mp3, 2)));
    }
}

#[test]
fn video_selection_defaults_to_full_and_both_buttons_are_reachable() {
    for source in [Format::Mp4, Format::Webm] {
        for (i, format) in source
            .targets()
            .into_iter()
            .enumerate()
            .filter(|(_, f)| f.is_video())
        {
            for preset in [0, 1] {
                let mut wheel = Wheel::new(source);
                wheel.animate = false;
                let start = Instant::now();
                let (dx, dy) = direction(i);
                let (x, y) = (dx * 63., dy * 63.);
                assert_eq!(wheel.hit(x, y), Some((format, 1)));
                wheel.hover(x, y, start);
                wheel.hover(x, y, start + Duration::from_millis(349));
                assert!(!wheel.options);
                wheel.hover(x, y, start + Duration::from_millis(350));
                let strip = wheel.strip().unwrap().0;
                assert_eq!(strip.labels, ["Быстро", "Полный"]);
                assert_eq!(wheel.preset, 1);
                let [left, top, width, height] = strip.button(preset);
                let end = (left + width / 2., top + height / 2.);
                for step in 1..=10 {
                    let t = step as f32 / 10.;
                    wheel.hover(
                        x + (end.0 - x) * t,
                        y + (end.1 - y) * t,
                        start + Duration::from_millis(350 + step * 20),
                    );
                }
                assert_eq!(wheel.hit(end.0, end.1), Some((format, preset)));
            }
        }
    }
}

#[test]
fn seams_are_neutral_and_hover_reverses() {
    let mut wheel = Wheel::new(Format::Jpg);
    wheel.animate = true;
    let start = Instant::now();
    for i in 0..6 {
        let angle = (30. + 60. * i as f32).to_radians();
        for r in 25..=105 {
            assert_eq!(
                wheel.hit(angle.cos() * r as f32, angle.sin() * r as f32),
                None
            );
        }
    }
    wheel.hover(32., -55., start);
    wheel.hover(32., -55., start + Duration::from_millis(60));
    let half = wheel.expansion(0);
    assert!((half - 0.5).abs() < 0.01);
    wheel.hover(64., 0., start + Duration::from_millis(65));
    assert_eq!(half, wheel.expansion(0));
    wheel.hover(64., 0., start + Duration::from_millis(95));
    assert!(wheel.expansion(0) < half && wheel.expansion(1) > 0.);
    wheel.hover(64., 0., start + Duration::from_millis(220));
    assert!(!wheel.moving());
    wheel.animate = false;
    wheel.hover(0., 0., start + Duration::from_millis(230));
    assert!(!wheel.moving());
}

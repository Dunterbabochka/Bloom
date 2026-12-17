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

// Keep the bottom of the strip above an expanded vertical MP3 petal.
pub const STRIP_BOTTOM: f32 = -117.;
pub const STRIP_TOP: f32 = STRIP_BOTTOM - 32.;

pub fn direction(index: usize, count: usize) -> (f32, f32) {
    let angle = if count == 1 {
        -90.
    } else {
        -60. + index as f32 * 360. / count as f32
    };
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

    pub fn strip(&self) -> Option<([&'static str; 3], f32)> {
        Some((self.strip_format?.options()?, self.strip.amount()))
    }

    pub fn hit(&self, x: f32, y: f32) -> Option<(Format, usize)> {
        if self.options && (STRIP_TOP..=STRIP_BOTTOM).contains(&y) {
            for i in 0..3 {
                if (x - (i as f32 - 1.) * 94.).abs() <= 45. {
                    return Some((self.active?, i));
                }
            }
        }
        if !(24.0..=116.).contains(&x.hypot(y)) {
            return None;
        }
        self.targets.iter().enumerate().find_map(|(i, f)| {
            let (dx, dy) = direction(i, self.targets.len());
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
    for (i, f) in wheel.targets.iter().enumerate() {
        let (x, y) = direction(i, 6);
        assert_eq!(wheel.hit(x * 63., y * 63.), Some((*f, 1)));
    }
    assert!(wheel.hover(32., -55., start));
    assert!(!wheel.options);
    wheel.hover(32., -55., start + Duration::from_millis(350));
    assert_eq!(wheel.hit(94., -125.), Some((Png, 2)));
    wheel.hover(0., 0., start + Duration::from_millis(400));
    assert_eq!(wheel.hit(94., -125.), None);
    assert_eq!(Wheel::new(Wav).hit(0., -65.), Some((Mp3, 1)));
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

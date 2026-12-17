use crate::convert::Format;
use std::time::{Duration, Instant};

pub struct Wheel {
    pub source: Format,
    pub targets: Vec<Format>,
    pub active: Option<Format>,
    pub options: bool,
    pub preset: usize,
    pub expansion: f32,
    since: Instant,
    last_hit: Instant,
}

pub fn direction(index: usize, count: usize) -> (f32, f32) {
    let angle = if count == 1 {
        -90.
    } else {
        -60. + index as f32 * 360. / count as f32
    };
    let (y, x) = angle.to_radians().sin_cos();
    (x, y)
}

impl Wheel {
    pub fn new(source: Format) -> Self {
        Self {
            source,
            targets: source.targets(),
            active: None,
            options: false,
            preset: 1,
            expansion: 0.,
            since: Instant::now(),
            last_hit: Instant::now(),
        }
    }
    pub fn hit(&self, x: f32, y: f32) -> Option<(Format, usize)> {
        if self.options && (-142. ..=-109.).contains(&y) {
            for i in 0..3 {
                if (x - (i as f32 - 1.) * 94.).abs() <= 45. {
                    return Some((self.active?, i));
                }
            }
        }
        let r = x.hypot(y);
        if !(24.0..=111.).contains(&r) {
            return None;
        }
        self.targets.iter().enumerate().find_map(|(i, f)| {
            let (dx, dy) = direction(i, self.targets.len());
            let forward = x * dx + y * dy;
            let across = (y * dx - x * dy).abs();
            let outer = if self.active == Some(*f) { 111. } else { 104. };
            (forward >= 23.
                && forward <= outer
                && across <= forward * 0.5774
                && ((forward - 71.) / (outer - 71.)).max(0.).powi(2) + (across / 39.).powi(2) <= 1.)
                .then_some((*f, 1))
        })
    }

    pub fn hover(&mut self, x: f32, y: f32, now: Instant) -> bool {
        let before = (self.active, self.options, self.preset);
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
            }
        } else if x.hypot(y) < 24.
            || !self.options
            || now.duration_since(self.last_hit) >= Duration::from_millis(300)
        {
            self.active = None;
            self.options = false;
            self.preset = 1;
        }
        let old = self.expansion;
        let t = (now.duration_since(self.since).as_secs_f32() / 0.12).min(1.);
        self.expansion = if self.active.is_some() {
            1. - (1. - t).powi(3)
        } else {
            0.
        };
        old != self.expansion || before != (self.active, self.options, self.preset)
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

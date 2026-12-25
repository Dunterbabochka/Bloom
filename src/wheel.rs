use crate::{
    convert::Format,
    motion::{self, Hover},
};
use std::time::{Duration, Instant};

mod video;
pub use video::{ModeBar, VideoMenu};

pub struct Wheel {
    pub source: Format,
    pub targets: Vec<Format>,
    pub active: Option<usize>,
    pub video: Option<VideoMenu>,
    pub options: bool,
    pub preset: usize,
    pub animate: bool,
    petals: Vec<Hover>,
    strip: Hover,
    strip_index: Option<usize>,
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
    fn above(self) -> bool {
        matches!(self.petal, 0 | 5)
    }

    pub fn opacity(self, progress: f32, video: bool) -> f32 {
        // Wait until the switch clears the option row.
        if video && self.above() {
            ((progress - 0.65) / 0.35).clamp(0., 1.)
        } else {
            progress
        }
    }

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
pub struct PetalShape {
    pub distance: f32,
    pub length: f32,
    pub width: f32,
}

fn in_petal(forward: f32, across: f32, shape: PetalShape) -> bool {
    let x = 42. + (forward - shape.distance) / shape.length;
    let y = across.abs() / shape.width;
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
        Self::with_size(source, None)
    }

    pub fn with_size(source: Format, bytes: Option<u64>) -> Self {
        let now = Instant::now();
        let targets = source.targets();
        Self {
            source,
            petals: vec![Hover::default(); targets.len()],
            targets,
            active: None,
            video: source.is_video().then(|| VideoMenu::new(bytes)),
            options: false,
            preset: 1,
            animate: motion::enabled(),
            strip: Hover::default(),
            strip_index: None,
            since: now,
            last_hit: now,
            last_tick: now,
        }
    }

    pub fn expansion(&self, i: usize) -> f32 {
        self.petals[i].amount()
    }

    pub fn shape(&self, i: usize) -> PetalShape {
        let open = self.expansion(i);
        let quality =
            if i == VideoMenu::QUALITY && self.video.as_ref().is_some_and(|v| v.face(i) < 0.) {
                open
            } else {
                0.
            };
        // Extend the outer end of the HD petal, keeping its root at the hub.
        PetalShape {
            distance: 63. + 6. * open + 16. * quality,
            length: 1. + 0.12 * open + 32. / 82. * quality,
            width: 1. + 0.12 * open + 0.10 * quality,
        }
    }

    pub fn mode_bar(&self) -> Option<ModeBar> {
        self.video.as_ref()?;
        // The upper video and MP3 presets occupy the same vertical space.
        let lift = self
            .strip()
            .filter(|(s, _)| s.above())
            .map_or(0., |(_, t)| motion::out(t));
        Some(ModeBar::new(lift))
    }

    pub fn select_tab(&mut self, x: f32, y: f32, now: Instant) -> bool {
        let Some(mode) = self.mode_bar().and_then(|b| b.hit(x, y)) else {
            return false;
        };
        if let Some(video) = &mut self.video {
            video.switch(mode, now, self.animate);
        }
        self.active = None;
        self.options = false;
        true
    }

    pub fn strip(&self) -> Option<(Strip, f32)> {
        let petal = self.strip_index?;
        let strip = Strip {
            labels: self.targets[petal].options()?,
            petal,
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
        // A release on a preview petal or during either turn must never select
        // the format that occupied this petal before the preview.
        if self.video.as_ref().is_some_and(VideoMenu::preview) {
            return None;
        }
        let (index, preset) = self.hover_target(x, y)?;
        Some((self.targets[index], preset))
    }

    fn hover_target(&self, x: f32, y: f32) -> Option<(usize, usize)> {
        if self.options {
            let (strip, progress) = self.strip()?;
            if self.video.is_none() || strip.opacity(progress, true) > 0. {
                for i in 0..strip.labels.len() {
                    if crate::canvas::inside(strip.button(i), x, y) {
                        return Some((self.active?, i));
                    }
                }
            }
        }
        if !(24.0..=148.).contains(&x.hypot(y)) {
            return None;
        }
        (0..self.targets.len()).find_map(|i| {
            let (dx, dy) = direction(i);
            in_petal(x * dx + y * dy, y * dx - x * dy, self.shape(i)).then_some((i, 1))
        })
    }

    pub fn moving(&self) -> bool {
        self.video.as_ref().is_some_and(VideoMenu::moving)
            || self.strip.moving(self.options)
            || self
                .petals
                .iter()
                .enumerate()
                .any(|(i, petal)| petal.moving(self.active == Some(i)))
    }

    pub fn hover(&mut self, x: f32, y: f32, now: Instant) -> bool {
        let before = (self.active, self.options, self.preset);
        let elapsed = now.saturating_duration_since(self.last_tick);
        self.last_tick = now;
        let inside = x.hypot(y) < 24.;
        let tab = self.mode_bar().and_then(|b| b.hit(x, y));
        let mut changed = self
            .video
            .as_mut()
            .is_some_and(|v| v.update(inside, tab, now, self.animate));
        if tab.is_some() {
            // Keep the lifted switch under the pointer until the mode changes.
            if self.video.as_ref().is_some_and(VideoMenu::preview) || !self.options {
                self.active = None;
                self.options = false;
                self.preset = 1;
            } else {
                self.last_hit = now;
            }
        } else if let Some((index, preset)) = self.hover_target(x, y) {
            if self.active != Some(index) {
                self.since = now;
                self.active = Some(index);
                self.options = false;
            }
            self.last_hit = now;
            self.preset = preset;
            let f = self.targets[index];
            if !self.video.as_ref().is_some_and(VideoMenu::preview)
                && now.duration_since(self.since) >= Duration::from_millis(350)
                && f.options().is_some()
            {
                if !self.options {
                    log_event!("MENU options {}", f.name());
                }
                self.options = true;
                self.strip_index = Some(index);
            }
        } else if inside
            || !self.options
            || now.duration_since(self.last_hit) >= Duration::from_millis(300)
        {
            self.active = None;
            self.options = false;
            self.preset = 1;
        }
        changed |= before != (self.active, self.options, self.preset);
        let duration = if self.video.as_ref().is_some_and(VideoMenu::preview) {
            210
        } else {
            120
        };
        for (i, petal) in self.petals.iter_mut().enumerate() {
            let active = self.active == Some(i);
            let dt = if active != (before.0 == Some(i)) {
                Duration::ZERO
            } else {
                elapsed
            };
            changed |= petal.advance_over(active, dt, self.animate, duration);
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
            self.strip_index = None;
        }
        changed
    }
}

#[test]
fn mode_tabs_reverse_in_place_and_never_start_conversion() {
    let mut wheel = Wheel::new(Format::Webm);
    wheel.animate = true;
    let start = Instant::now();
    let ms = |t| start + Duration::from_millis(t);
    let bar = wheel.mode_bar().unwrap();
    let (x, y) = bar.point(50., 0.);
    let (left, top) = bar.point(-40., 0.);
    assert_eq!(bar.hit(0., -90.), None);
    assert!(!wheel.select_tab(0., -90., start));
    assert_eq!(bar.hit(x, y), Some(true));
    assert_eq!(bar.hit(left, top), Some(false));
    wheel.hover(x, y, start);
    wheel.hover(x, y, ms(99));
    assert!(!wheel.video.as_ref().unwrap().compression);
    wheel.hover(x, y, ms(100));
    wheel.hover(x, y, ms(325));
    let current = wheel.video.as_ref().unwrap().slide();
    assert!(current > 0. && current < 1.);
    assert!(wheel.select_tab(left, top, ms(325)));
    assert_eq!(wheel.video.as_ref().unwrap().slide(), current);
    assert!(wheel.hit(63., 0.).is_none());
    wheel.hover(left, top, ms(400));
    assert!(wheel.video.as_ref().unwrap().slide() < current);
    wheel.hover(left, top, ms(800));
    assert!(!wheel.moving());
    assert!(wheel.hit(63., 0.).is_some());
    for source in [Format::Wav, Format::Jpg] {
        let mut other = Wheel::new(source);
        assert!(other.mode_bar().is_none());
        assert!(!other.select_tab(x, y, start));
    }
}

#[test]
fn quality_petal_extends_its_hit_area_and_retracts() {
    let mut wheel = Wheel::new(Format::Mp4);
    wheel.animate = true;
    let start = Instant::now();
    let ms = |t| start + Duration::from_millis(t);
    assert!(wheel.select_tab(50., -127., start));
    wheel.hover(63., 0., ms(450));
    assert_eq!(wheel.active, Some(VideoMenu::QUALITY));
    assert!(wheel.hover_target(140., 0.).is_none());
    wheel.hover(63., 0., ms(555));
    assert!((wheel.expansion(1) - 0.5).abs() < 0.01);
    wheel.hover(63., 0., ms(670));
    wheel.hover(143., 0., ms(1000));
    assert_eq!(wheel.active, Some(VideoMenu::QUALITY));
    assert!(wheel.hit(143., 0.).is_none());
    assert!(!wheel.options);
    wheel.hover(149., 0., ms(1040));
    wheel.hover(149., 0., ms(1290));
    assert_eq!(wheel.active, None);
    assert!(wheel.hover_target(143., 0.).is_none());
    assert!(!wheel.moving());
}

#[test]
fn preset_strip_leaves_room_for_video_switch() {
    for index in [0, 5] {
        let mut wheel = Wheel::new(Format::Mp4);
        wheel.animate = true;
        let start = Instant::now();
        let (x, y) = direction(index);
        for ms in [0, 350, 480] {
            wheel.hover(63. * x, 63. * y, start + Duration::from_millis(ms));
        }
        let bar = wheel.mode_bar().unwrap();
        let strip = wheel.strip().unwrap().0;
        for i in 0..strip.labels.len() {
            let [x, y, w, h] = strip.button(i);
            assert_eq!(bar.hit(x + w / 2., y + h / 2.), None);
            assert_eq!(
                wheel.hit(x + w / 2., y + h / 2.),
                Some((wheel.targets[index], i))
            );
        }
        let (x, y) = bar.point(50., 0.);
        assert!(wheel.select_tab(x, y, start + Duration::from_millis(500)));
        wheel.hover(x, y, start + Duration::from_millis(1000));
        assert!(wheel.strip().is_none());
        assert!(wheel.video.as_ref().unwrap().compression);
        assert_eq!(wheel.mode_bar().unwrap().hit(50., -126.), Some(true));
    }
}

#[test]
fn video_dwell_is_continuous_and_rearms_only_after_exit() {
    let mut wheel = Wheel::with_size(Format::Mp4, Some(100_000_000));
    wheel.animate = true;
    let start = Instant::now();
    let ms = |t| start + Duration::from_millis(t);
    wheel.hover(0., 0., ms(0));
    assert!(wheel.moving());
    wheel.hover(10., 2., ms(500));
    assert_eq!(wheel.video.as_ref().unwrap().fill, 0.5);
    wheel.hover(24., 0., ms(999));
    assert_eq!(wheel.video.as_ref().unwrap().fill, 0.);
    wheel.hover(0., 0., ms(1000));
    wheel.hover(0., 0., ms(1999));
    assert_eq!(wheel.hit(63., 0.), Some((Format::Mov, 1)));
    wheel.hover(0., 0., ms(2000));
    assert!(wheel.video.as_ref().unwrap().compression);
    assert!(wheel.moving());
    assert_eq!(wheel.hit(63., 0.), None);
    wheel.hover(0., 0., ms(2180));
    let v = wheel.video.as_ref().unwrap();
    assert!(v.face(5) < 0. && v.face(4) > 0.);
    wheel.hover(0., 0., ms(2400));
    assert!(!wheel.moving());
    assert!(!wheel.hover(0., 0., ms(6000)));
    let v = wheel.video.as_ref().unwrap();
    assert!(v.compression);
    assert_eq!(
        VideoMenu::LABELS,
        ["Баланс", "HD", "Размер", "−65%", "−50%", "−25%"]
    );
    for i in 0..6 {
        let (x, y) = direction(i);
        for dt in [0, 400] {
            wheel.hover(x * 63., y * 63., ms(6100 + i as u64 * 500 + dt));
            assert_eq!(wheel.active, Some(i));
            assert_eq!(wheel.hit(x * 63., y * 63.), None);
            assert!(wheel.strip().is_none());
        }
    }
    wheel.hover(0., 0., ms(9200));
    wheel.hover(0., 0., ms(10200));
    assert_eq!(wheel.hit(63., 0.), None);
    wheel.hover(0., 0., ms(10600));
    assert_eq!(wheel.hit(63., 0.), Some((Format::Mov, 1)));
    assert_eq!(wheel.hit(0., 0.), None);
    assert!(!wheel.moving());
}

#[test]
fn video_hold_without_motion_and_other_media() {
    let now = Instant::now();
    for source in [Format::Jpg, Format::Wav, Format::Webm] {
        let mut wheel = Wheel::with_size(source, Some(7_500_000));
        wheel.animate = false;
        wheel.hover(0., 0., now);
        wheel.hover(0., 0., now + Duration::from_millis(999));
        assert!(wheel.hit(63., 0.).is_some());
        wheel.hover(0., 0., now + Duration::from_secs(1));
        assert_eq!(wheel.hit(63., 0.).is_none(), source.is_video());
        assert!(!wheel.moving());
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
        menu.hover(x, -55., start + Duration::from_millis(475));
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

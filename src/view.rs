use crate::{
    canvas::{Box2, Canvas},
    convert::Format,
    imaging::Thumbnail,
    prefs::{Prefs, Theme},
    wheel::{direction, Wheel},
};
use anyhow::Result;

const WHITE: u32 = 0xffffff;
const BLUE: [u32; 2] = [0x4985ff, 0x283ae6];

mod compression;
mod glass;
mod settings;
pub use settings::*;

fn mix(a: u32, b: u32, t: f32) -> u32 {
    let channel = |shift: u32| {
        let v = ((a >> shift) & 255) as f32;
        let end = ((b >> shift) & 255) as f32;
        ((v + (end - v) * t).round() as u32) << shift
    };
    channel(16) | channel(8) | channel(0)
}

pub fn wheel(
    c: &Canvas,
    wheel: &Wheel,
    dark: bool,
    thumb: Option<&Thumbnail>,
    reveal: f32,
) -> Result<()> {
    // The logical hit areas stay at full size throughout the opening.
    c.opacity(reveal, || {
        c.zoom(0.58 + 0.42 * reveal, || petals(c, wheel, dark))?;
        c.zoom(0.86 + 0.14 * reveal, || center(c, wheel, thumb))
    })
}

fn petals(c: &Canvas, wheel: &Wheel, dark: bool) -> Result<()> {
    let (face, edge, text, icon) = if dark {
        ([0xffffff, 0xdfe7ff], 0xb8d5ff, 0x131936, 0x2142ff)
    } else {
        ([0x354265, 0x101833], 0x8597bb, WHITE, 0x87ceff)
    };
    for (i, f) in wheel.targets.iter().enumerate() {
        let (dx, dy) = direction(i);
        let on = wheel.active == Some(i);
        let side = wheel.video.as_ref().map_or(1., |v| v.face(i));
        c.fold(dx, dy, side.abs(), || {
            let expansion = wheel.expansion(i);
            let tint = if side < 0. {
                crate::motion::out(expansion)
            } else if on {
                0.35 + 0.65 * expansion
            } else {
                0.65 * expansion
            };
            let shape = wheel.shape(i);
            let d = shape.distance;
            let (x, y) = (dx * d, dy * d - 8.);
            let (blue, rim) = if side < 0. {
                ([0x247aff, 0x112ee2], 0x71d6ff)
            } else {
                (BLUE, WHITE)
            };
            c.petal(
                dx,
                dy,
                shape,
                [mix(face[0], blue[0], tint), mix(face[1], blue[1], tint)],
                mix(edge, rim, tint),
            )?;
            let fg = mix(icon, WHITE, tint);
            let ink = mix(text, WHITE, tint);
            if side < 0. {
                return compression::petal(c, wheel, i, (x, y), fg, ink);
            }
            if f.is_video() {
                c.line(
                    &[
                        (x - 5., y - 9.),
                        (x + 9., y),
                        (x - 5., y + 9.),
                        (x - 5., y - 9.),
                    ],
                    2.,
                    fg,
                )?;
            } else if !f.is_image() {
                for (i, h) in [3., 7., 10., 6., 3.].iter().enumerate() {
                    let xx = x - 8. + 4. * i as f32;
                    c.line(&[(xx, y - h), (xx, y + h)], 2., fg)?;
                }
            } else {
                c.line(
                    &[
                        (x - 7., y - 10.),
                        (x + 2., y - 10.),
                        (x + 8., y - 4.),
                        (x + 8., y + 9.),
                        (x - 7., y + 9.),
                        (x - 7., y - 10.),
                    ],
                    1.7,
                    fg,
                )?;
                c.line(
                    &[(x + 2., y - 10.), (x + 2., y - 4.), (x + 8., y - 4.)],
                    1.6,
                    fg,
                )?;
                c.line(
                    &[
                        (x - 4., y + 5.),
                        (x - 1., y + 1.),
                        (x + 1., y + 4.),
                        (x + 3., y + 2.),
                        (x + 5., y + 5.),
                        (x - 4., y + 5.),
                    ],
                    1.4,
                    fg,
                )?;
                c.panel([x - 4., y - 5., 2.5, 2.5], 1.25, [fg; 2], 0)?;
            }
            c.text([x - 24., y + 10., 48., 18.], f.name(), 13., ink, true, true)
        })?;
    }
    if let (Some(video), Some(bar)) = (&wheel.video, wheel.mode_bar()) {
        c.mode_bar(bar, video.slide(), dark)?;
    }
    if let Some((options, progress)) = wheel.strip() {
        let alpha = options.opacity(progress, wheel.video.is_some());
        c.opacity(alpha, || {
            for (i, s) in options.labels.iter().enumerate() {
                let mut b = options.button(i);
                let d = 8. * (1. - progress);
                if b[1] < 0. {
                    b[1] += d;
                }
                b[3] -= d;
                let on = i == wheel.preset;
                c.panel(b, 16., if on { BLUE } else { face }, edge)?;
                c.text(
                    b,
                    s,
                    if s.len() > 24 { 9.5 } else { 11. },
                    if on { WHITE } else { text },
                    true,
                    true,
                )?;
            }
            Ok(())
        })?;
    }
    Ok(())
}

fn center(c: &Canvas, wheel: &Wheel, thumb: Option<&Thumbnail>) -> Result<()> {
    if let Some(video) = &wheel.video {
        return compression::center(c, wheel, video);
    }
    c.panel([-24., -24., 48., 48.], 24., [0x407eff, 0x7531ab], WHITE)?;
    source_label(c, wheel, thumb)
}

fn source_label(c: &Canvas, wheel: &Wheel, thumb: Option<&Thumbnail>) -> Result<()> {
    if let Some(img) = thumb {
        c.thumbnail(img)?;
    } else {
        c.text(
            [-20., -22., 40., 26.],
            if wheel.source.is_image() {
                "▧"
            } else if wheel.source.is_video() {
                "▶"
            } else {
                "♫"
            },
            17.,
            WHITE,
            true,
            true,
        )?;
    }
    let badge = [-18., 4., 36., 15.];
    c.panel(badge, 7., [0x10173a; 2], 0)?;
    c.text(badge, wheel.source.name(), 10., WHITE, true, true)?;
    Ok(())
}

pub fn status(c: &Canvas, n: u8, text: &str, dark: bool, progress: f32) -> Result<()> {
    c.zoom(0.88 + 0.12 * progress, || {
        draw_status(c, n, text, dark, progress)
    })
}

fn draw_status(c: &Canvas, n: u8, text: &str, dark: bool, progress: f32) -> Result<()> {
    let (face, ink, green) = if dark {
        ([0xf2f6ff; 2], 0x12204a, 0x007552)
    } else {
        ([0x1a2346; 2], WHITE, 0x52ebb2)
    };
    c.panel([-24., -24., 48., 48.], 24., face, 0x9babd6)?;
    if n == 100 {
        let a = (progress * 3.).min(1.);
        let b = ((progress * 3. - 1.) / 2.).max(0.);
        c.line(&[(-11., 0.), (-11. + 8. * a, 8. * a)], 4., green)?;
        if b > 0. {
            c.line(&[(-3., 8.), (-3. + 14. * b, 8. - 16. * b)], 4., green)?;
        }
    } else {
        let steps = (n as f32 * progress).round() as u8;
        let points = (0..=steps)
            .map(|p| {
                let (y, x) = (std::f32::consts::TAU * p as f32 / 100.).sin_cos();
                (22. * y, -22. * x)
            })
            .collect::<Vec<_>>();
        c.line(&points, 3., 0x467aff)?;
        c.text(
            [-23., -22., 46., 44.],
            &format!("{n}%"),
            12.,
            ink,
            true,
            true,
        )?;
    }
    let label = if text.chars().count() > 23 {
        format!("{}…", text.chars().take(22).collect::<String>())
    } else {
        text.to_string()
    };
    let w = (label.chars().count() as f32 * 8. + 20.).min(208.);
    let b = [-w / 2., 32., w, 26.];
    c.panel(b, 13., face, 0x9babd6)?;
    c.text(
        b,
        &label,
        11.,
        if n == 100 { green } else { ink },
        true,
        true,
    )
}

#[test]
fn video_menus() -> Result<()> {
    let _apt = crate::Apartment::sta()?;
    let c = Canvas::new(900., 696., 1.)?;
    c.begin();
    c.panel([0., 0., 900., 696.], 0., [0x173e89, 0x231843], 0)?;
    for i in 0..5 {
        let mut menu = Wheel::new(Format::Mp4);
        menu.animate = false;
        let (x, y) = direction(i);
        let now = std::time::Instant::now();
        menu.hover(x * 63., y * 63., now);
        menu.hover(
            x * 63.,
            y * 63.,
            now + std::time::Duration::from_millis(350),
        );
        c.transform(
            150. + (i % 3) as f32 * 300.,
            198. + (i / 3) as f32 * 348.,
            1.,
        );
        wheel(&c, &menu, i % 2 == 0, None, 1.)?;
    }
    c.transform(750., 546., 1.);
    status(&c, 48, "MP4 → WEBM · ≈2:31", true, 1.)?;
    c.finish()?;
    if let Some(dir) = std::env::var_os("BLOOM_RENDER_DIR") {
        let file = std::fs::File::create(std::path::PathBuf::from(dir).join("Video.png"))?;
        let mut enc = png::Encoder::new(file, c.width, c.height);
        enc.set_color(png::ColorType::Rgba);
        enc.write_header()?.write_image_data(&c.pixels()?)?;
    }
    Ok(())
}

#[test]
fn media_menus() -> Result<()> {
    let _apt = crate::Apartment::sta()?;
    let c = Canvas::new(600., 348., 1.5)?;
    c.begin();
    c.panel([0., 0., 600., 348.], 0., [0x173e89, 0x231843], 0)?;
    for (i, format) in [Format::Opus, Format::Webm].into_iter().enumerate() {
        let mut menu = Wheel::new(format);
        menu.animate = false;
        if format.is_video() {
            let now = std::time::Instant::now();
            menu.hover(-32., -55., now);
            menu.hover(-32., -55., now + std::time::Duration::from_millis(350));
            assert!(menu.options);
        }
        c.transform(150. + i as f32 * 300., 198., 1.);
        wheel(&c, &menu, i == 0, None, 1.)?;
    }
    c.finish()?;
    if let Some(dir) = std::env::var_os("BLOOM_RENDER_DIR") {
        let file = std::fs::File::create(std::path::PathBuf::from(dir).join("Media.png"))?;
        let mut enc = png::Encoder::new(file, c.width, c.height);
        enc.set_color(png::ColorType::Rgba);
        enc.write_header()?.write_image_data(&c.pixels()?)?;
    }
    Ok(())
}

#[test]
fn motion_frames() -> Result<()> {
    use std::time::{Duration, Instant};
    let _apt = crate::Apartment::sta()?;
    let mut menu = Wheel::new(Format::Jpg);
    menu.animate = true;
    let now = Instant::now();
    for scale in [0.75, 1., 1.5, 2.] {
        let mut last_coverage = 0;
        for reveal in [0.08, 0.5, 1.] {
            let frame = Canvas::new(300., 300., scale)?;
            frame.begin();
            frame.transform(150., 150., 1.);
            frame.input_area(None)?;
            wheel(&frame, &menu, true, None, reveal)?;
            frame.finish()?;
            let pixels = frame.pixels()?;
            let alpha = |x: usize, y: usize| pixels[(y * frame.width as usize + x) * 4 + 3];
            assert_eq!(alpha(0, 0), 0);
            assert_eq!(alpha((150. * scale) as usize, (83. * scale) as usize), 1);
            let coverage = pixels
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|p| p[3] > 5)
                .count();
            assert!(coverage > last_coverage);
            last_coverage = coverage;
        }
    }

    // Render the live paths to a small contact sheet for visual regressions.
    let c = Canvas::new(900., 600., 1.)?;
    c.begin();
    c.panel([0., 0., 900., 600.], 0., [0x173e89, 0x231843], 0)?;
    for (i, t) in [0.25, 0.65, 1.].into_iter().enumerate() {
        c.transform(150. + i as f32 * 300., 150., 1.);
        wheel(&c, &menu, true, None, t)?;
    }
    for (i, elapsed) in [0, 350, 410, 470].into_iter().enumerate() {
        menu.hover(32., -55., now + Duration::from_millis(elapsed));
        if i >= 2 {
            c.transform(150. + (i - 2) as f32 * 300., 450., 1.);
            wheel(&c, &menu, true, None, 1.)?;
        }
    }
    c.transform(750., 450., 1.);
    status(&c, 100, "Фото.png", true, 0.7)?;
    c.finish()?;
    if let Some(dir) = std::env::var_os("BLOOM_RENDER_DIR") {
        let file = std::fs::File::create(std::path::PathBuf::from(dir).join("Motion.png"))?;
        let mut enc = png::Encoder::new(file, c.width, c.height);
        enc.set_color(png::ColorType::Rgba);
        enc.write_header()?.write_image_data(&c.pixels()?)?;
    }
    Ok(())
}

#[test]
fn renders() -> Result<()> {
    let _apt = crate::Apartment::sta()?;
    for theme in [Theme::Light, Theme::Dark] {
        let mut settings = Settings::new(Prefs {
            theme,
            ..Default::default()
        });
        settings.startup = false;
        let frame = settings.render(1., None)?;
        let c = &frame.canvas;
        let bytes = c.pixels()?;
        let alpha = |x: usize, y: usize| bytes[(y * c.width as usize + x) * 4 + 3];
        assert_eq!(alpha(0, 0), 0);
        assert_eq!(alpha(450, 200), 255);
        assert_eq!(alpha(200, 40), 255);
        assert_eq!(alpha(CENTER.0 as usize, CENTER.1 as usize), 255);
        let save = |c: &Canvas, suffix: &str| -> Result<()> {
            if let Some(dir) = std::env::var_os("BLOOM_RENDER_DIR") {
                let file = std::fs::File::create(
                    std::path::PathBuf::from(dir).join(format!("{theme:?}{suffix}.png")),
                )?;
                let mut enc = png::Encoder::new(file, c.width, c.height);
                enc.set_color(png::ColorType::Rgba);
                enc.write_header()?.write_image_data(&c.pixels()?)?;
            }
            Ok(())
        };
        save(c, "")?;
        // Changing transparency must invalidate the cached backdrop. Spaces
        // between panels should receive mouse input in either mode.
        settings.translucent = true;
        let mut frame = settings.render(1., Some(frame))?;
        let glass = frame.canvas.pixels()?;
        assert!((115..190).contains(&glass[(200 * frame.canvas.width as usize + 450) * 4 + 3]));
        assert_eq!(glass[3], 0);
        for demo in 1..=2 {
            settings.demo = demo;
            frame = settings.render(1., Some(frame))?;
        }
        settings.translucent = false;
        settings.demo = 0;
        let restored = settings.render(1., Some(frame))?;
        assert!(restored.canvas.pixels()? == bytes);
        if std::env::var_os("BLOOM_RENDER_DIR").is_some() {
            save(&settings.render(1.5, None)?.canvas, "@1.5x")?;
        }
        settings.prefs.use_control = true;
        settings.prefs.hotkey = 'W';
        settings.prefs.scale = 150;
        settings.prefs.replace_original = true;
        settings.startup = true;
        save(&settings.render(1.25, None)?.canvas, "-large")?;
    }
    Ok(())
}

use super::{mix, Canvas, Result, Wheel, WHITE};
use crate::{motion, wheel::VideoMenu};

fn icon(c: &Canvas, i: usize, x: f32, y: f32, color: u32) -> Result<()> {
    let line = |points: &[(f32, f32)], weight| c.line_at((x, y), points, weight, color);
    match i {
        0 => {
            line(&[(0., -9.), (0., 9.)], 1.65)?;
            line(&[(-6., 9.), (6., 9.)], 1.7)?;
            line(&[(-10., -6.), (10., -6.)], 1.6)?;
            for dx in [-7., 7.] {
                line(
                    &[
                        (dx - 4., 2.),
                        (dx, -6.),
                        (dx + 4., 2.),
                        (dx + 2., 4.),
                        (dx - 2., 4.),
                        (dx - 4., 2.),
                        (dx + 4., 2.),
                    ],
                    1.35,
                )?;
            }
        }
        VideoMenu::QUALITY => {
            line(
                &[
                    (-10., -3.),
                    (-6., -8.),
                    (6., -8.),
                    (10., -3.),
                    (0., 9.),
                    (-10., -3.),
                ],
                1.7,
            )?;
            line(&[(-10., -3.), (10., -3.)], 1.4)?;
            line(
                &[(-6., -8.), (-3.5, -3.), (0., -8.), (3.5, -3.), (6., -8.)],
                1.3,
            )?;
            line(&[(-3.5, -3.), (0., 9.), (3.5, -3.)], 1.35)?;
        }
        2 => {
            line(&[(-9., 10.), (4., -3.)], 1.7)?;
            line(
                &[
                    (-5., 6.),
                    (-5.5, 1.),
                    (-4., -3.),
                    (1., -8.),
                    (4., -9.),
                    (7., -8.),
                    (9., -5.),
                    (9., -2.),
                    (7., 1.),
                    (3., 1.),
                    (5., 3.),
                    (1., 6.),
                    (-5., 6.),
                ],
                1.55,
            )?;
        }
        _ => {
            let count = 6 - i;
            for k in 0..count {
                let cy = (k as f32 - (count - 1) as f32 * 0.5) * 6.;
                line(&[(-7.5, cy - 3.), (0., cy + 3.), (7.5, cy - 3.)], 2.15)?;
            }
        }
    }
    Ok(())
}

pub(super) fn petal(
    c: &Canvas,
    wheel: &Wheel,
    i: usize,
    pos: (f32, f32),
    fg: u32,
    ink: u32,
) -> Result<()> {
    let (x, y) = pos;
    let open = wheel.expansion(i);
    let quality = i == VideoMenu::QUALITY;
    let x = if quality { x + 5. * open } else { x };
    icon(c, i, x, y, fg)?;
    let label = VideoMenu::LABELS[i];
    let size = if matches!(i, 0 | 2) { 12. } else { 13.5 };
    // Hide the short label before revealing the long one in the same slot.
    if quality && open > 0.4 {
        let reveal = ((open - 0.4) / 0.42).min(1.);
        return c.opacity(reveal, || {
            c.text(
                [x - 40., y + 9. + 3. * (1. - reveal), 80., 20.],
                "Качество",
                14.,
                ink,
                true,
                true,
            )
        });
    }
    let reveal = if quality {
        (1. - open / 0.4).max(0.)
    } else {
        1.
    };
    c.opacity(reveal, || {
        c.text([x - 27., y + 10., 54., 18.], label, size, ink, true, true)
    })
}

pub(super) fn center(c: &Canvas, wheel: &Wheel, video: &VideoMenu) -> Result<()> {
    let compress = video.slide();
    let colors = [
        mix(0x407eff, 0x3c73ff, compress),
        mix(0x7531ab, 0x21177f, compress),
    ];
    c.panel([-24., -24., 48., 48.], 24., colors, WHITE)?;
    let ring = if video.fill == 1. {
        (video.position * 2. - 1.).abs()
    } else {
        motion::out((video.fill * 7.).min(1.))
    };
    let scale = 1. - 0.16 * ring - 0.1 * (std::f32::consts::PI * compress).sin();
    c.zoom(scale, || {
        c.opacity((1. - 2. * compress).max(0.), || {
            super::source_label(c, wheel, None)
        })?;
        c.opacity((2. * compress - 1.).max(0.), || {
            c.shade(
                [-8., -14., 16., 11.5],
                3.,
                [0., -14., 0., 11.5],
                [(0., WHITE, 1.), (1., WHITE, 1.)],
                1.35,
            )?;
            c.line(
                &[(-1.5, -11.), (3., -8.25), (-1.5, -5.5), (-1.5, -11.)],
                1.2,
                WHITE,
            )?;
            let size = if video.size.is_empty() {
                wheel.source.name()
            } else {
                &video.size
            };
            c.text([-22., 0., 44., 16.], size, 10., WHITE, true, true)
        })
    })?;
    c.opacity(ring, || {
        c.shade(
            [-21., -21., 42., 42.],
            21.,
            [0., -21., 0., 42.],
            [(0., WHITE, 0.22), (1., WHITE, 0.30)],
            2.6,
        )?;
        c.progress_arc(21., video.fill)
    })
}

#[test]
fn video_preview_frames() -> Result<()> {
    use std::time::{Duration, Instant};
    let _apt = crate::Apartment::sta()?;
    let dir = std::env::var_os("BLOOM_VIDEO_FRAMES").map(std::path::PathBuf::from);
    let mut menu = Wheel::with_size(super::Format::Mp4, Some(100_000_000));
    menu.animate = true;
    let now = Instant::now();
    let c = Canvas::new(340., 300., 1.5)?;
    for frame in 0..225 {
        let point = match frame {
            0..=17 => (0., -72.),
            18..=62 => (50., -126.),
            63..=110 => (68., 0.),
            111..=135 => (-63., 0.),
            _ => (0., 0.),
        };
        menu.hover(point.0, point.1, now + Duration::from_millis(frame * 20));
        if dir.is_none() && !matches!(frame, 0 | 32 | 50 | 70 | 87 | 130 | 170 | 195 | 224) {
            continue;
        }
        c.begin();
        c.panel([0., 0., 340., 300.], 0., [0x1e2563, 0x261538], 0)?;
        c.transform(156., 171., 1.);
        c.glow(
            [-156., -171., 340., 300.],
            0.,
            [-30., -30., 190., 180.],
            0x5347d7,
            0.38,
        )?;
        super::wheel(&c, &menu, true, None, 1.)?;
        c.finish()?;
        if let Some(dir) = &dir {
            let file = std::fs::File::create(dir.join(format!("{frame:03}.png")))?;
            let mut enc = png::Encoder::new(file, c.width, c.height);
            enc.set_color(png::ColorType::Rgba);
            enc.set_compression(png::Compression::Fast);
            enc.write_header()?.write_image_data(&c.pixels()?)?;
        }
    }
    assert!(!menu.video.as_ref().unwrap().compression);
    Ok(())
}

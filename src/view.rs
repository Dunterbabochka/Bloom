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
pub const PICK: Box2 = [675., 32., 141., 36.];
pub const MIN: Box2 = [832., 32., 38., 36.];
pub const CLOSE: Box2 = [879., 32., 38., 36.];
pub const THEME: Box2 = [43., 148., 381., 39.];
pub const SAVE: Box2 = [43., 394., 381., 39.];
pub const DEMO: Box2 = [516., 590., 359., 39.];
pub const RESET: Box2 = [347., 233., 77., 29.];
pub const KEY: Box2 = [292., 595., 132., 39.];
pub const SLIDER: Box2 = [38., 267., 391., 34.];

pub struct Settings {
    pub prefs: Prefs,
    pub startup: bool,
    pub recording: bool,
    pub demo: usize,
    pub demo_progress: f32,
    pub wheel: Wheel,
}
impl Settings {
    pub fn new(prefs: Prefs) -> Self {
        Self {
            prefs,
            startup: crate::prefs::startup(),
            recording: false,
            demo: 0,
            demo_progress: 1.,
            wheel: Wheel::new(Format::Jpg),
        }
    }
    pub fn render(&self, scale: f32, reuse: Option<Canvas>) -> Result<Canvas> {
        let c = match reuse {
            Some(canvas) => canvas,
            None => Canvas::new(956., 706., scale)?,
        };
        c.begin();
        let p = self.prefs;
        let dark = p.dark();
        let (bg, line, ink, hint, base, selected, accent) = if dark {
            (
                [0x212f50, 0x111932],
                0x758ac3,
                0xf6f7ff,
                0xc0cbe7,
                0x1e2949,
                0x314889,
                0xa4cdff,
            )
        } else {
            (
                [0xffffff, 0xeaf0ff],
                0xb8ccff,
                0x111b46,
                0x3c517d,
                0xe8efff,
                0xffffff,
                0x2248ff,
            )
        };
        let edge = if dark { 0x4c5e85 } else { line };
        for b in [
            [24., 18., 908., 64.],
            [24., 100., 419., 103.],
            [24., 215., 419., 121.],
            [24., 348., 419., 143.],
            [24., 503., 419., 64.],
            [24., 579., 419., 71.],
            [460., 100., 472., 550.],
            [24., 663., 344., 30.],
            [662., 663., 270., 30.],
        ] {
            c.panel(b, 18., bg, line)?;
        }
        for x in [48., 58.] {
            for y in [38., 48., 58.] {
                c.panel([x, y, 4., 4.], 2., [line; 2], 0)?;
            }
        }
        for i in 0..6 {
            let (x, y) = direction(i, 6);
            c.panel(
                [92. + x * 11., 44. + y * 11., 12., 12.],
                6.,
                [0x27c6ff, 0x1338ff],
                0,
            )?;
        }
        c.panel([94., 46., 8., 8.], 4., [WHITE; 2], 0)?;
        c.text([127., 17., 100., 64.], "Bloom", 26., ink, false, true)?;
        c.line(&[(228., 37.), (228., 63.)], 1., line)?;
        c.text([250., 18., 230., 64.], "Настройки", 19., hint, false, false)?;
        let shortcut = p.shortcut();
        for (b, label) in [
            (PICK, "⊞   Выбрать файл"),
            (MIN, "—"),
            (CLOSE, "×"),
            (RESET, &format!("{}%  ↺", p.scale)[..]),
            (
                KEY,
                if self.recording {
                    "Нажмите букву"
                } else {
                    &shortcut
                },
            ),
        ] {
            c.panel(b, 11., [base, if dark { 0x28365b } else { 0xdde8ff }], edge)?;
            c.text(
                b,
                label,
                if b == CLOSE { 22. } else { 14. },
                if b == RESET { accent } else { ink },
                true,
                false,
            )?;
        }
        for (x, y, symbol, title) in [
            (43., 126., "▣", "Тема оформления"),
            (43., 248., "⤢", "Масштаб меню"),
            (43., 374., "⇄", "После конвертации"),
            (43., 535., "⊞", "Запускать вместе с Windows"),
            (43., 615., "⌨", "Вызов меню"),
            (483., 126., "◉", "Предпросмотр"),
        ] {
            c.text([x - 4., y - 17., 29., 34.], symbol, 21., hint, true, false)?;
            c.text([x + 33., y - 15., 284., 30.], title, 16., ink, false, false)?;
        }
        c.panel(
            [460., 152., 472., 498.],
            17.,
            if dark {
                [0x16387c, 0x372569]
            } else {
                [0xc4d8ff, 0xd7cbff]
            },
            0,
        )?;
        let choices = |b: Box2, labels: &[&str], value: usize| -> Result<()> {
            c.panel(b, 12., [base; 2], edge)?;
            let w = b[2] / labels.len() as f32;
            for (i, s) in labels.iter().enumerate() {
                let box_ = [b[0] + i as f32 * w + 3., b[1] + 3., w - 6., b[3] - 6.];
                if value == i {
                    c.panel(box_, 10., [selected; 2], if dark { line } else { 0 })?;
                }
                c.text(
                    box_,
                    s,
                    13.5,
                    if value == i { ink } else { hint },
                    true,
                    false,
                )?;
            }
            Ok(())
        };
        choices(
            THEME,
            &["Как в Windows", "Светлая", "Тёмная"],
            match p.theme {
                Theme::System => 0,
                Theme::Light => 1,
                Theme::Dark => 2,
            },
        )?;
        choices(
            SAVE,
            &["Новый файл", "Заменить оригинал"],
            usize::from(p.replace_original),
        )?;
        choices(DEMO, &["Меню", "Процесс", "Готово"], self.demo)?;
        let s = p.scale as f32 / 100.;
        let knob = 46. + 375. * (p.scale - 75) as f32 / 75.;
        c.panel(
            [43., 281., 381., 6.],
            3.,
            [if dark { 0x405177 } else { 0xcbdafa }; 2],
            0,
        )?;
        c.panel([43., 281., knob - 42., 6.], 3., [0x3964ff; 2], 0)?;
        c.panel([knob - 9., 275., 18., 18.], 9., [0x3964ff; 2], 0)?;
        c.panel([knob - 4., 280., 8., 8.], 4., [WHITE; 2], 0)?;
        c.text([43., 297., 60., 26.], "75%", 13., hint, false, false)?;
        c.text([390., 297., 40., 26.], "150%", 13., hint, true, false)?;
        c.text(
            [100., 297., 260., 26.],
            &format!("Меню {:.0} px  ·  Круг {:.0} px", 210. * s, 48. * s),
            13.,
            hint,
            true,
            false,
        )?;
        let lines = if p.replace_original {
            [
                "После проверки результата Bloom отправит исходный",
                "файл в корзину.",
            ]
        } else {
            [
                "Копия появится рядом с исходником. Если имя занято,",
                "Bloom добавит номер.",
            ]
        };
        for (i, line) in lines.iter().enumerate() {
            c.text(
                [43., 441. + 17. * i as f32, 380., 18.],
                line,
                13.,
                hint,
                false,
                false,
            )?;
        }
        let switch = if self.startup {
            0x365afa
        } else if dark {
            0x465679
        } else {
            0xa4b9e2
        };
        c.panel([382., 523., 42., 24.], 12., [switch; 2], 0)?;
        c.panel(
            [if self.startup { 403. } else { 385. }, 526., 18., 18.],
            9.,
            [WHITE; 2],
            0,
        )?;
        c.text(
            [28., 663., 336., 30.],
            &format!(
                "ⓘ   Наведите курсор на файл и удерживайте {}.",
                p.shortcut()
            ),
            12.5,
            hint,
            true,
            false,
        )?;
        c.text(
            [663., 663., 268., 30.],
            "▣   При закрытии Bloom остаётся в трее",
            12.5,
            hint,
            true,
            false,
        )?;
        c.transform(696., 386., s);
        let t = self.demo_progress;
        match self.demo {
            0 => wheel(&c, &self.wheel, dark, None, t)?,
            1 => status(&c, 68, "JPG → PNG", dark, t)?,
            _ => status(&c, 100, "Фото.png", dark, t)?,
        }
        c.finish()?;
        Ok(c)
    }
}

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
        let (dx, dy) = direction(i, wheel.targets.len());
        let on = wheel.active == Some(*f);
        let expansion = wheel.expansion(i);
        let tint = if on {
            0.35 + 0.65 * expansion
        } else {
            0.65 * expansion
        };
        let d = 63. + 6. * expansion;
        let (x, y) = (dx * d, dy * d - 8.);
        c.petal(
            dx,
            dy,
            expansion,
            [mix(face[0], BLUE[0], tint), mix(face[1], BLUE[1], tint)],
            mix(edge, WHITE, tint),
        )?;
        let fg = mix(icon, WHITE, tint);
        if *f == Format::Mp3 {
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
        c.text(
            [x - 24., y + 10., 48., 18.],
            f.name(),
            13.,
            mix(text, WHITE, tint),
            true,
            true,
        )?;
    }
    if let Some((options, progress)) = wheel.strip() {
        c.opacity(progress, || {
            for (i, s) in options.iter().enumerate() {
                let h = 24. + 8. * progress;
                let b = [
                    -139. + 94. * i as f32,
                    crate::wheel::STRIP_BOTTOM - h,
                    90.,
                    h,
                ];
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
    c.panel([-24., -24., 48., 48.], 24., [0x407eff, 0x7531ab], WHITE)?;
    if let Some(img) = thumb {
        c.thumbnail(img)?;
    } else {
        c.text(
            [-20., -22., 40., 26.],
            if wheel.source == Format::Wav {
                "♫"
            } else {
                "▧"
            },
            17.,
            WHITE,
            true,
            true,
        )?;
    }
    c.panel([-16., 4., 32., 15.], 7., [0x10173a; 2], 0)?;
    c.text(
        [-16., 4., 32., 15.],
        wheel.source.name(),
        10.,
        WHITE,
        true,
        true,
    )?;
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
            frame.input_area(true, false)?;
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
        let c = settings.render(1., None)?;
        let bytes = c.pixels()?;
        let alpha = |x: usize, y: usize| bytes[(y * 956 + x) * 4 + 3];
        assert_eq!(alpha(450, 200), 0);
        assert_eq!(alpha(200, 40), 255);
        assert_eq!(alpha(696, 386), 255);
        if let Some(dir) = std::env::var_os("BLOOM_RENDER_DIR") {
            let file = std::fs::File::create(
                std::path::PathBuf::from(dir).join(format!("{theme:?}.png")),
            )?;
            let mut enc = png::Encoder::new(file, c.width, c.height);
            enc.set_color(png::ColorType::Rgba);
            enc.write_header()?.write_image_data(&bytes)?;
        }
        for demo in 1..=2 {
            settings.demo = demo;
            settings.render(1.25, None)?;
        }
    }
    Ok(())
}

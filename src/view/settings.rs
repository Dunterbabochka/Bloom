use super::{
    direction, glass, status, wheel, Box2, Canvas, Format, Prefs, Result, Theme, Wheel, WHITE,
};
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap;

pub const WIDTH: f32 = 956.;
pub const HEIGHT: f32 = 676.;
pub const WINDOW_RADIUS: f32 = 30.;
pub const HEADER: Box2 = [2., 2., 952., 63.];
pub const PICK: Box2 = [667., 13., 160., 39.];
pub const MIN: Box2 = [842., 13., 42., 39.];
pub const CLOSE: Box2 = [897., 13., 41., 39.];
pub const THEME: Box2 = [34., 130., 394., 39.];
pub const SAVE: Box2 = [34., 369., 394., 39.];
pub const DEMO: Box2 = [506., 548., 386., 39.];
pub const RESET: Box2 = [341., 213., 86., 30.];
const KEY_ROW: Box2 = [17., 541., 426., 64.];
const KEY_CENTER: f32 = KEY_ROW[1] + KEY_ROW[3] * 0.5;
pub const KEY: Box2 = [293., KEY_CENTER - 20., 134., 40.];
pub const SLIDER: Box2 = [28., 243., 406., 33.];
pub const STARTUP: Box2 = [17., 475., 426., 54.];
pub const CENTER: (f32, f32) = (698., 358.);
pub const CARDS: [Box2; 6] = [
    [17., 82., 426., 102.],
    [17., 197., 426., 117.],
    [17., 325., 426., 138.],
    STARTUP,
    KEY_ROW,
    [455., 82., 485., 523.],
];
const TRACK: Box2 = [37., 256., 388., 6.];
const THUMB: f32 = 11.;
const SEGMENT_INSET: f32 = 3.;

fn segment_width(b: Box2, count: usize) -> f32 {
    (b[2] - 2. * SEGMENT_INSET) / count as f32
}

pub fn segment_at(b: Box2, x: f32, count: usize) -> usize {
    (((x - b[0] - SEGMENT_INSET) / segment_width(b, count)) as usize).min(count - 1)
}

pub fn scale_at(x: f32) -> i32 {
    let fraction = (x - TRACK[0] - 3.) / (TRACK[2] - 6.);
    75 + 5 * (fraction * 15.).round().clamp(0., 15.) as i32
}
fn knob_at(scale: i32) -> f32 {
    TRACK[0] + 3. + (TRACK[2] - 6.) * (scale - 75) as f32 / 75.
}

#[test]
fn shortcut_is_centered_in_card() {
    let pad = KEY[1] - KEY_ROW[1];
    assert_eq!(pad, KEY_ROW[1] + KEY_ROW[3] - KEY[1] - KEY[3]);
    assert_eq!(KEY_CENTER, KEY[1] + KEY[3] * 0.5);
    assert_eq!(KEY[0] + KEY[2], RESET[0] + RESET[2]);
}

#[test]
fn slider_hits_match_drawing() {
    for scale in (75..=150).step_by(5) {
        let x = knob_at(scale);
        assert_eq!(scale_at(x), scale);
        for side in [x - THUMB, x + THUMB] {
            assert!(crate::canvas::inside(SLIDER, side, TRACK[1]));
        }
    }
    assert_eq!(scale_at(-100.), 75);
    assert_eq!(scale_at(WIDTH), 150);
}

pub struct Settings {
    pub prefs: Prefs,
    pub startup: bool,
    pub recording: bool,
    pub demo: usize,
    pub demo_progress: f32,
    pub wheel: Wheel,
    pub translucent: bool,
}

// Keep the static Direct2D bitmap with its render target. Both are released
// when the window moves to another DPI, minimizes, or goes back to the tray.
pub struct SettingsFrame {
    pub canvas: Canvas,
    background: ID2D1Bitmap,
    dark: bool,
    translucent: bool,
}

impl Settings {
    fn preview_wheel(prefs: Prefs) -> Wheel {
        let mut wheel = Wheel::new(Format::Jpg);
        wheel.animate &= !prefs.effects.lite();
        wheel
    }

    pub fn reset_wheel(&mut self) {
        self.wheel = Self::preview_wheel(self.prefs);
    }

    pub fn new(prefs: Prefs) -> Self {
        Self {
            prefs,
            startup: crate::prefs::startup(),
            recording: false,
            demo: 0,
            demo_progress: 1.,
            wheel: Self::preview_wheel(prefs),
            translucent: false,
        }
    }

    pub fn render(&self, scale: f32, reuse: Option<SettingsFrame>) -> Result<SettingsFrame> {
        let dark = self.prefs.dark();
        let frame = match reuse {
            Some(f) if f.dark == dark && f.translucent == self.translucent => f,
            old => {
                let canvas = match old {
                    Some(f) => f.canvas,
                    None => Canvas::new(WIDTH, HEIGHT, scale)?,
                };
                canvas.begin();
                background(&canvas, dark, self.translucent)?;
                canvas.finish()?;
                SettingsFrame {
                    background: canvas.snapshot()?,
                    canvas,
                    dark,
                    translucent: self.translucent,
                }
            }
        };
        let c = &frame.canvas;
        c.begin();
        c.blit(&frame.background, 1., 0., 1.);
        self.controls(c, dark)?;
        c.finish()?;
        Ok(frame)
    }

    fn controls(&self, c: &Canvas, dark: bool) -> Result<()> {
        let p = self.prefs;
        let (ink, hint) = colors(dark);
        let choices = |b: Box2, labels: &[&str], value: usize| -> Result<()> {
            let w = segment_width(b, labels.len());
            for (i, s) in labels.iter().enumerate() {
                let item = [
                    b[0] + SEGMENT_INSET + i as f32 * w,
                    b[1] + SEGMENT_INSET,
                    w,
                    b[3] - 2. * SEGMENT_INSET,
                ];
                let selected = value == i;
                if selected {
                    glass::active(c, item, 13.)?;
                }
                c.text(
                    item,
                    s,
                    14.5,
                    if selected { WHITE } else { ink },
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
        let knob = knob_at(p.scale);
        let y = TRACK[1] + 3.;
        c.panel(
            [TRACK[0], TRACK[1], knob - TRACK[0], 6.],
            3.,
            [0x638fee, 0x3e63d6],
            0,
        )?;
        let thumb = [knob - THUMB, y - THUMB, THUMB * 2., THUMB * 2.];
        c.panel(thumb, THUMB, [0x7197f1, 0x365bca], 0x81a3fa)?;
        c.glow(thumb, THUMB, [knob - 5., y - 9., 12., 8.], WHITE, 0.68)?;
        c.panel([knob - 5.5, y - 5.5, 11., 11.], 5.5, [WHITE, 0xd4e1ff], 0)?;
        c.text(RESET, &format!("{}%  ↺", p.scale), 14.5, ink, true, false)?;
        c.text(
            [96., 276., 270., 28.],
            &format!("Меню {:.0} px  ·  Круг {:.0} px", 210. * s, 48. * s),
            14.,
            hint,
            true,
            false,
        )?;

        let lines = if p.replace_original {
            [
                "После проверки исходник попадёт в корзину.",
                "При извлечении MP3 видео всегда сохраняется.",
            ]
        } else {
            [
                "Копия появится рядом с исходником. Если имя занято,",
                "Bloom добавит номер.",
            ]
        };
        for (i, line) in lines.iter().enumerate() {
            c.text(
                [36., 414. + 18. * i as f32, 391., 19.],
                line,
                14.,
                hint,
                false,
                false,
            )?;
        }
        let switch = [381., 489., 45., 26.];
        if self.startup {
            glass::active(c, switch, 13.)?;
        } else {
            let track = if dark {
                [0x8581b1, 0x484578]
            } else {
                [0x98a6cc, 0x7787ae]
            };
            c.panel(switch, 13., track, 0)?;
        }
        c.panel(
            [if self.startup { 403. } else { 383. }, 491.5, 21., 21.],
            10.5,
            [WHITE, 0xe5eaff],
            0,
        )?;
        let shortcut = p.shortcut();
        if self.recording {
            glass::active(c, KEY, 14.)?;
        }
        c.text(
            KEY,
            if self.recording {
                "Нажмите букву"
            } else {
                &shortcut
            },
            15.,
            if self.recording { WHITE } else { ink },
            true,
            false,
        )?;
        let help = [17., 619., if p.use_control { 427. } else { 381. }, 36.];
        glass::button(c, help, 18., dark)?;
        c.text(
            help,
            &format!("ⓘ    Наведите курсор на файл и удерживайте {shortcut}."),
            13.5,
            ink,
            true,
            false,
        )?;

        self.preview(c, dark)
    }

    // Include the option strip above the flower and the shadow below it.
    // Even at 150% this region ends before the three preview tabs.
    pub fn preview_area(&self) -> Box2 {
        let s = self.prefs.scale as f32 / 100.;
        [CENTER.0 - 145. * s, CENTER.1 - 153. * s, 290. * s, 279. * s]
    }

    pub fn render_preview(&self, frame: &SettingsFrame) -> Result<Box2> {
        let area = self.preview_area();
        let c = &frame.canvas;
        c.repaint(area, || {
            c.blit(&frame.background, 1., 0., 1.);
            self.preview(c, frame.dark)
        })?;
        Ok(area)
    }

    fn preview(&self, c: &Canvas, dark: bool) -> Result<()> {
        c.transform(CENTER.0, CENTER.1, self.prefs.scale as f32 / 100.);
        let t = self.demo_progress;
        match self.demo {
            0 => {
                c.glow(
                    [-140., -120., 280., 246.],
                    0.,
                    [0., 5., 132., 119.],
                    0x090831,
                    0.39 * t,
                )?;
                wheel(c, &self.wheel, dark, None, t)
            }
            1 => status(c, 68, "JPG → PNG", dark, t),
            _ => status(c, 100, "Фото.png", dark, t),
        }
    }
}

#[test]
fn preview_patch_matches_full_redraw() -> Result<()> {
    let _apt = crate::Apartment::sta()?;
    for (dpi, scale, translucent) in [(1., 75, false), (1.25, 100, true), (1.5, 150, true)] {
        let mut s = Settings::new(Prefs {
            scale,
            theme: Theme::Light,
            ..Default::default()
        });
        s.translucent = translucent;
        s.wheel.animate = false;
        let mut frame = s.render(dpi, None)?;
        let now = std::time::Instant::now();
        for (x, y, ms) in [(32., -55., 0), (32., -55., 400), (0., 0., 800)] {
            s.wheel
                .hover(x, y, now + std::time::Duration::from_millis(ms));
            s.render_preview(&frame)?;
            let patch = frame.canvas.pixels()?;
            frame = s.render(dpi, Some(frame))?;
            let full = frame.canvas.pixels()?;
            if let Some(i) = patch.iter().zip(full.iter()).position(|(a, b)| a != b) {
                let width = frame.canvas.width as usize;
                panic!(
                    "dpi={dpi} scale={scale} ms={ms} at {},{} got {} wanted {}",
                    i / 4 % width,
                    i / 4 / width,
                    patch[i],
                    full[i]
                );
            }
        }
    }
    Ok(())
}

fn colors(dark: bool) -> (u32, u32) {
    if dark {
        (0xfaf9ff, 0xeaeaff)
    } else {
        (0x131936, 0x34426c)
    }
}

fn background(c: &Canvas, dark: bool, translucent: bool) -> Result<()> {
    let (ink, hint) = colors(dark);
    glass::window(c, dark, translucent)?;
    glass::card(c, HEADER, 29., dark)?;
    for b in CARDS {
        glass::card(c, b, 20., dark)?;
    }
    glass::preview(c, dark)?;
    header(c, ink, dark)?;
    for (x, y, title) in [
        (46., 106., "Тема оформления"),
        (46., 227., "Масштаб меню"),
        (46., 346., "После конвертации"),
        (46., 502., "Запускать вместе с Windows"),
        (46., KEY_CENTER, "Вызов меню"),
        (481., 106., "Предпросмотр"),
    ] {
        c.text([x + 24., y - 15., 302., 30.], title, 17., ink, false, false)?;
    }
    icons(c, if dark { 0xb9dbff } else { 0x305cb9 })?;
    for b in [THEME, SAVE, DEMO, KEY, RESET] {
        glass::button(c, b, 14., dark)?;
    }
    c.panel(
        TRACK,
        3.,
        if dark {
            [0x7169a4, 0x514b82]
        } else {
            [0xb6c1ed, 0xabb7df]
        },
        0,
    )?;
    c.text([36., 276., 60., 28.], "75%", 14., hint, false, false)?;
    c.text([389., 276., 46., 28.], "150%", 14., hint, true, false)?;
    let tray = [658., 619., 281., 36.];
    glass::button(c, tray, 18., dark)?;
    c.line(&[(673., 639.), (678., 634.), (683., 639.)], 1.6, ink)?;
    c.text(
        [688., 619., 243., 36.],
        "При закрытии Bloom остаётся в трее",
        13.5,
        ink,
        true,
        false,
    )
}

// Vector outlines keep the symbols aligned even when Windows substitutes
// a different font for the system glyphs.
fn icons(c: &Canvas, color: u32) -> Result<()> {
    let outline = |b, r| c.shade(b, r, b, [(0., color, 1.), (1., color, 1.)], 1.6);
    let line = |(x, y), points: &[(f32, f32)]| {
        c.transform(x, y, 1.);
        let result = c.line(points, 1.65, color);
        c.transform(0., 0., 1.);
        result
    };
    outline([41.5, 101.5, 9., 9.], 4.5)?;
    for i in 0..8 {
        let (y, x) = (i as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
        line((46., 106.), &[(7. * x, 7. * y), (10. * x, 10. * y)])?;
    }
    for d in [1., -1.] {
        line((46., 227.), &[(d, -d), (7. * d, -7. * d)])?;
        line(
            (46., 227.),
            &[(d, -7. * d), (7. * d, -7. * d), (7. * d, -d)],
        )?;
        line((46., 346.), &[(-8. * d, -4. * d), (8. * d, -4. * d)])?;
        line(
            (46., 346.),
            &[(4. * d, -8. * d), (8. * d, -4. * d), (4. * d, 0.)],
        )?;
        for side in [1., -1.] {
            c.panel([42. + 5. * d, 498. + 5. * side, 8., 8.], 1.3, [color; 2], 0)?;
        }
        line(
            (481., 106.),
            &[
                (-10., 0.),
                (-7., 3.5 * d),
                (-4., 5.5 * d),
                (0., 6.3 * d),
                (4., 5.5 * d),
                (7., 3.5 * d),
                (10., 0.),
            ],
        )?;
    }
    outline([478., 103., 6., 6.], 3.)?;
    outline([35.5, KEY_CENTER - 7., 21., 14.], 3.)?;
    for y in [KEY_CENTER - 3., KEY_CENTER] {
        for x in [39., 42.5, 46., 49.5, 53.] {
            c.line(&[(x - 0.9, y), (x + 0.9, y)], 1.45, color)?;
        }
    }
    c.line(
        &[(41., KEY_CENTER + 3.5), (51., KEY_CENTER + 3.5)],
        1.5,
        color,
    )
}

fn header(c: &Canvas, ink: u32, dark: bool) -> Result<()> {
    let muted = if dark { 0xa8acd4 } else { 0x7384b2 };
    for x in [25., 36.] {
        for y in [22., 32., 42.] {
            c.panel([x - 2., y - 2., 4., 4.], 2., [muted; 2], 0)?;
        }
    }
    for i in 0..6 {
        let (x, y) = direction(i);
        c.panel(
            [68. + x * 11., 26. + y * 11., 12., 12.],
            6.,
            [0x27c6ff, 0x1338ff],
            0,
        )?;
    }
    c.panel([70., 28., 8., 8.], 4., [WHITE; 2], 0)?;
    c.text([105., 0., 99., 64.], "Bloom", 27., ink, false, true)?;
    c.line(&[(204., 19.), (204., 45.)], 1., muted)?;
    c.text([225., 0., 237., 64.], "Настройки", 20., ink, false, false)?;
    for b in [PICK, MIN, CLOSE] {
        glass::button(c, b, 15., dark)?;
    }
    c.line(
        &[
            (686., 38.),
            (686., 27.),
            (692., 27.),
            (694., 29.),
            (700., 29.),
            (700., 38.),
            (685., 38.),
        ],
        1.4,
        ink,
    )?;
    c.line(&[(686., 30.5), (700., 30.5)], 1.2, ink)?;
    c.text(
        [711., 13., 113., 39.],
        "Выбрать файл",
        14.5,
        ink,
        false,
        false,
    )?;
    c.line(&[(856., 33.), (870., 33.)], 1.6, ink)?;
    c.line(&[(913., 28.), (922., 37.)], 1.7, ink)?;
    c.line(&[(913., 37.), (922., 28.)], 1.7, ink)
}

//! The scene, rims and shadows are baked into the settings bitmap once
//! per theme, transparency mode and DPI. Only controls change on interaction.
use super::{Box2, Canvas, Result, HEIGHT, WHITE, WIDTH, WINDOW_RADIUS};

fn inset([x, y, w, h]: Box2, d: f32) -> Box2 {
    [x + d, y + d, w - 2. * d, h - 2. * d]
}
fn vertical([x, y, _, h]: Box2) -> Box2 {
    [x, y, 0., h]
}

pub fn window(c: &Canvas, dark: bool, translucent: bool) -> Result<()> {
    let b = [1., 1., WIDTH - 2., HEIGHT - 2.];
    let alpha = match (translucent, dark) {
        (false, _) => 1.,
        (true, false) => 0.53,
        (true, true) => 0.59,
    };
    let [top, mid, bottom] = if dark {
        [0x111e39, 0x141933, 0x1d1b3c]
    } else {
        [0xdeeefe, 0xd7e3fb, 0xe9e5ff]
    };
    c.shade(
        b,
        WINDOW_RADIUS,
        vertical(b),
        [(0., top, alpha), (0.5, mid, alpha), (1., bottom, alpha)],
        0.,
    )?;

    // Keep the same pools of colour on a flat desktop and in light mode.
    let strength = if dark { 1. } else { 0.73 } * if translucent { 0.55 } else { 1. };
    for (area, color, a) in [
        ([105., 75., 386., 327.], 0x54d8fa, 0.36),
        ([511., 235., 368., 435.], 0x4672f4, 0.31),
        ([907., 48., 298., 238.], 0x7ccaff, 0.28),
        ([25., 583., 444., 405.], 0x8770f6, 0.41),
        ([421., 700., 315., 202.], 0x5daaff, 0.34),
        ([925., 669., 475., 415.], 0xff80ae, 0.38),
        ([963., 644., 150., 165.], 0xffbe88, 0.38),
    ] {
        c.glow(b, WINDOW_RADIUS, area, color, a * strength)?;
    }
    rim(c, b, WINDOW_RADIUS, dark)
}

// Approximate refraction with a narrow shadow and an opposing band of
// colour just inside the white specular edge. Never read desktop pixels.
fn rim(c: &Canvas, b: Box2, r: f32, dark: bool) -> Result<()> {
    let [x, y, w, h] = b;
    let axis = [x, y, w * 0.34, h];
    let contrast = if dark { 0.58 } else { 1. };
    c.shade(
        inset(b, 2.4),
        r - 2.4,
        axis,
        [
            (0., 0x203878, 0.11),
            (0.38, 0x2a4593, 0.035),
            (0.74, 0x71a1fd, 0.05),
            (1., 0xe1fcff, 0.16 * contrast),
        ],
        3.8,
    )?;
    c.shade(
        inset(b, 1.15),
        r - 1.15,
        [x, y + h, w, -h],
        [
            (0., 0xb793ff, 0.38 * contrast),
            (0.21, 0x98caff, 0.04),
            (0.72, 0x84e7ff, 0.07),
            (1., 0xadf6ff, 0.44 * contrast),
        ],
        1.35,
    )?;
    c.shade(
        b,
        r,
        axis,
        [
            (0., WHITE, 0.96 * contrast),
            (0.3, WHITE, 0.56 * contrast),
            (0.58, 0xe9f9ff, 0.20),
            (0.87, 0x90a7e4, 0.23),
            (1., WHITE, 0.8 * contrast),
        ],
        1.25,
    )?;
    for (cx, cy) in [(x + r * 0.42, y + 2.), (x + w - r * 0.42, y + h - 2.)] {
        c.glow(b, r, [cx, cy, 52., 9.], WHITE, 0.38 * contrast)?;
    }
    Ok(())
}

pub fn card(c: &Canvas, b: Box2, r: f32, dark: bool) -> Result<()> {
    let [x, y, w, h] = b;
    // The title bar is flush with the window. Only the inset cards float.
    if w < WIDTH * 0.75 {
        for (d, a) in [(3., 0.035), (1.5, 0.075), (0.6, 0.11)] {
            c.shade(
                inset(b, -d),
                r + d,
                vertical(b),
                [(0., 0x0e255c, 0.), (1., 0x0e255c, a)],
                d * 2.,
            )?;
        }
    }
    let surface = if dark {
        [
            (0., 0x809edb, 0.26),
            (0.4, 0x21345a, 0.41),
            (1., 0x141c3d, 0.49),
        ]
    } else {
        [(0., WHITE, 0.63), (0.4, WHITE, 0.42), (1., 0xf3faff, 0.52)]
    };
    c.shade(b, r, [x, y, w * 0.32, h], surface, 0.)?;
    c.glow(b, r, [x + 12., y, w * 0.55, h], 0xe2fcff, 0.085)?;
    rim(c, b, r, dark)
}

pub fn preview(c: &Canvas, dark: bool) -> Result<()> {
    let b = [457., 133., 481., 470.];
    let r = 18.;
    let [top, mid, bottom] = if dark {
        [0x12356b, 0x292d78, 0x783c6a]
    } else {
        [0x8ddcfe, 0xa39efd, 0xffbac6]
    };
    c.shade(
        b,
        r,
        b,
        [(0., top, 0.46), (0.5, mid, 0.24), (1., bottom, 0.43)],
        0.,
    )?;
    c.glow(b, r, [509., 475., 275., 220.], 0x63c7fa, 0.23)?;
    c.glow(b, r, [906., 273., 186., 279.], 0xb586fb, 0.21)?;
    c.glow(b, r, [759., 583., 269., 166.], 0xf192b1, 0.16)?;
    c.shade(
        b,
        r,
        vertical(b),
        [(0., 0x435786, 0.14), (1., WHITE, 0.26)],
        1.,
    )
}

pub fn button(c: &Canvas, b: Box2, r: f32, dark: bool) -> Result<()> {
    let (top, bottom, edge, a) = if dark {
        (0xa5c7ff, 0x1b2b4d, 0xc3deff, 0.16)
    } else {
        (WHITE, 0xafc6ef, 0x536e9c, 0.42)
    };
    c.shade(
        b,
        r,
        vertical(b),
        [(0., top, a), (1., bottom, a * 0.69)],
        0.,
    )?;
    c.shade(
        b,
        r,
        vertical(b),
        [
            (0., WHITE, if dark { 0.3 } else { 0.83 }),
            (0.49, edge, 0.12),
            (1., edge, 0.24),
        ],
        1.,
    )
}

pub fn active(c: &Canvas, b: Box2, r: f32) -> Result<()> {
    let [x, y, w, h] = b;
    c.shade(
        inset(b, -1.5),
        r + 1.5,
        vertical(b),
        [(0., 0x4561c6, 0.02), (1., 0x25439c, 0.16)],
        3.,
    )?;
    c.shade(
        b,
        r,
        [x, y, w * 0.48, h],
        [
            (0., 0x4975df, 0.98),
            (0.5, 0x3562cf, 0.98),
            (1., 0x4c55c6, 0.98),
        ],
        0.,
    )?;
    c.glow(b, r, [x + 7., y + 1., w * 0.49, h * 0.29], WHITE, 0.31)?;
    c.glow(
        b,
        r,
        [x + w - 6., y + h, w * 0.45, h * 0.29],
        0x8cddff,
        0.36,
    )?;
    c.shade(
        b,
        r,
        b,
        [
            (0., WHITE, 0.86),
            (0.4, 0xa7bfff, 0.21),
            (0.84, 0x799aff, 0.28),
            (1., 0xb2eaff, 0.83),
        ],
        1.,
    )
}

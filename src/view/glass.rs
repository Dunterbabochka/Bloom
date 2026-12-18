//! Materials for the settings window. Everything except the moving controls
//! is rendered once per theme and DPI, using device-independent coordinates.
use super::{Box2, Canvas, Result, HEIGHT, WHITE, WIDTH, WINDOW_RADIUS};

fn inset([x, y, w, h]: Box2, d: f32) -> Box2 {
    [x + d, y + d, w - 2. * d, h - 2. * d]
}
fn vertical([x, y, _, h]: Box2) -> Box2 {
    [x, y, 0., h]
}

pub fn window(c: &Canvas, dark: bool, translucent: bool) -> Result<()> {
    let b = [1., 1., WIDTH - 2., HEIGHT - 2.];
    let r = WINDOW_RADIUS;
    let alpha = if translucent { 0.54 } else { 1. };
    let [top, mid, bottom] = if dark {
        [0x19173d, 0x1b154c, 0x33155d]
    } else {
        [0xe3e9ff, 0xd4e0ff, 0xe7d9ff]
    };
    c.shade(
        b,
        r,
        vertical(b),
        [(0., top, alpha), (0.5, mid, alpha), (1., bottom, alpha)],
        0.,
    )?;

    // Large, overlapping pools of colour keep the glass legible even when
    // the desktop behind it is white or Windows transparency is disabled.
    let strength = if dark { 1. } else { 0.35 } * if translucent { 0.45 } else { 1. };
    for (area, color, a) in [
        ([486., 212., 435., 505.], 0x273297, 0.39),
        ([148., 524., 390., 360.], 0x4c157e, 0.34),
        ([8., 79., 195., 240.], 0x7343c7, 0.48),
        ([-16., 398., 125., 530.], 0x7031b8, 0.62),
        ([984., 390., 346., 650.], 0x842050, 0.49),
        ([997., 679., 218., 234.], 0xdf443e, 0.68),
        ([571., 705., 463., 124.], 0xc52ba6, 0.55),
        ([153., 693., 392., 104.], 0x8946e4, 0.38),
    ] {
        c.glow(b, r, area, color, a * strength)?;
    }

    // Narrow, directional reflections. Keep the violet light inside the rim.
    let axis = [0., 0., WIDTH, HEIGHT];
    for (d, width, opacity) in [
        (5., 10., 0.028),
        (3.5, 7., 0.04),
        (2., 4., 0.08),
        (1.1, 2.2, 0.22),
        (0., 1.45, 1.),
    ] {
        c.shade(
            inset(b, d),
            r - d,
            axis,
            [
                (0., WHITE, opacity),
                (0.12, 0xc0adff, opacity * 0.72),
                (0.31, 0xb0aaff, opacity * 0.52),
                (0.51, 0xacebff, opacity * 0.68),
                (0.74, 0xffb7e5, opacity * 0.58),
                (0.94, 0xff977e, opacity * 0.81),
                (1., 0xfff7ce, opacity),
            ],
            width,
        )?;
    }
    for (x, y, color) in [(10., 9., 0xe9dcff), (946., 667., 0xffc898)] {
        c.glow(b, r, [x, y, 39., 22.], color, 0.36)?;
        c.glow(b, r, [x, y, 17., 10.], WHITE, 0.66)?;
    }
    c.shade(
        b,
        r,
        [0., HEIGHT, WIDTH, -HEIGHT],
        [
            (0., 0xffdbff, 0.88),
            (0.14, 0xb997ff, 0.),
            (0.8, WHITE, 0.),
            (1., WHITE, 0.9),
        ],
        1.45,
    )?;
    Ok(())
}

pub fn card(c: &Canvas, b: Box2, r: f32, dark: bool) -> Result<()> {
    let [x, y, w, h] = b;
    let (tint, alpha) = if dark {
        (0x161436, 0.33)
    } else {
        (WHITE, 0.48)
    };
    // Top surface catches light. The lower edge is slightly heavier.
    c.shade(
        b,
        r,
        vertical(b),
        [
            (
                0.,
                if dark { 0x594e87 } else { WHITE },
                if dark { 0.22 } else { 0.68 },
            ),
            (0.25, tint, alpha * 0.82),
            (1., tint, alpha),
        ],
        0.,
    )?;
    c.glow(b, r, [x, y, w * 0.28, h * 1.1], 0xd2c3ff, 0.075)?;
    c.shade(
        b,
        r,
        [x, y, w, 0.],
        [
            (0., 0xb18dff, 0.11),
            (0.06, 0x848eff, 0.),
            (0.94, WHITE, 0.),
            (1., 0xc6bdff, 0.035),
        ],
        0.,
    )?;
    c.shade(
        b,
        r,
        [x, y, w * 0.19, h],
        [
            (0., WHITE, 0.43),
            (0.45, 0xc7d6ff, 0.10),
            (0.85, if dark { 0xa993e5 } else { 0x7e8dcc }, 0.12),
            (1., WHITE, 0.22),
        ],
        0.9,
    )
}

pub fn preview(c: &Canvas, dark: bool) -> Result<()> {
    let b = [456., 133., 483., 471.];
    let r = 19.;
    if dark {
        c.shade(
            b,
            r,
            b,
            [
                (0., 0x192870, 0.44),
                (0.52, 0x252367, 0.21),
                (1., 0x571b55, 0.26),
            ],
            0.,
        )?;
        c.glow(b, r, [502., 146., 331., 264.], 0x293d9a, 0.16)?;
        c.glow(b, r, [687., 623., 358., 251.], 0x812dba, 0.14)?;
        c.glow(b, r, [954., 546., 215., 292.], 0xb44a70, 0.1)?;
    } else {
        c.shade(
            b,
            r,
            b,
            [
                (0., 0x88baff, 0.44),
                (0.55, 0xc2cbff, 0.4),
                (1., 0xffc1de, 0.42),
            ],
            0.,
        )?;
    }
    c.shade(
        b,
        r,
        [0., 133., 0., 23.],
        [(0., WHITE, 0.06), (1., WHITE, 0.)],
        0.,
    )
}

pub fn button(c: &Canvas, b: Box2, r: f32, dark: bool) -> Result<()> {
    let [x, y, w, _] = b;
    let (tint, bottom, edge, a) = if dark {
        (0x9489ed, 0x161539, 0xc5c4ff, 0.17)
    } else {
        (WHITE, 0xbcc9ef, 0x7584b8, 0.53)
    };
    c.shade(
        b,
        r,
        [x, y, w, 0.],
        [
            (0., 0xb8baff, 0.13),
            (0.1, 0x848eff, 0.),
            (0.84, WHITE, 0.),
            (1., 0xb8baff, 0.1),
        ],
        0.,
    )?;
    c.shade(
        b,
        r,
        vertical(b),
        [
            (0., tint, a * 1.15),
            (0.44, bottom, a),
            (0.79, bottom, a),
            (1., tint, a * 0.9),
        ],
        0.,
    )?;
    c.shade(
        b,
        r,
        vertical(b),
        [
            (0., WHITE, 0.37),
            (0.3, edge, 0.17),
            (0.77, edge, 0.12),
            (1., edge, 0.33),
        ],
        1.,
    )
}

pub fn active(c: &Canvas, b: Box2, r: f32) -> Result<()> {
    let [x, y, w, h] = b;
    for (d, a) in [(4., 0.014), (3., 0.028), (2., 0.05), (1., 0.095)] {
        c.shade(
            inset(b, -d),
            r + d,
            vertical(b),
            [(0., 0x7681ff, 0.), (1., 0x4768ff, a)],
            d * 2.,
        )?;
    }
    c.shade(
        b,
        r,
        vertical(b),
        [
            (0., 0x7288fb, 1.),
            (0.16, 0x4156d4, 1.),
            (0.49, 0x2d3cb5, 1.),
            (0.75, 0x2838b3, 1.),
            (0.94, 0x3852ed, 1.),
            (1., 0x6985ff, 1.),
        ],
        0.,
    )?;
    c.glow(b, r, [x + 7., y + 1., w * 0.36, h * 0.32], WHITE, 0.58)?;
    c.glow(
        b,
        r,
        [x + w - 6., y + h, w * 0.47, h * 0.29],
        0x8cddff,
        0.48,
    )?;
    c.shade(
        b,
        r,
        b,
        [
            (0., WHITE, 0.9),
            (0.4, 0xa7bfff, 0.26),
            (0.86, 0x799aff, 0.41),
            (1., 0xb2eaff, 0.93),
        ],
        1.,
    )
}

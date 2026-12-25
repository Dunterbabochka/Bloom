use super::*;
use crate::wheel::ModeBar;

impl Canvas {
    // Rounded annular segment: two concentric arcs and two semicircular caps.
    fn capsule_arc(
        &self,
        bar: ModeBar,
        start: f32,
        end: f32,
        cap: f32,
    ) -> Result<ID2D1PathGeometry> {
        let point = |distance, offset| {
            let (x, y) = bar.point(distance, offset);
            pt(x, y)
        };
        unsafe {
            let path = self.factory.CreatePathGeometry()?;
            let sink = path.Open()?;
            let arc = |end, radius, clockwise| {
                sink.AddArc(&D2D1_ARC_SEGMENT {
                    point: end,
                    size: D2D_SIZE_F {
                        width: radius,
                        height: radius,
                    },
                    sweepDirection: if clockwise {
                        D2D1_SWEEP_DIRECTION_CLOCKWISE
                    } else {
                        D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE
                    },
                    arcSize: D2D1_ARC_SIZE_SMALL,
                    rotationAngle: 0.,
                });
            };
            sink.BeginFigure(point(start, cap), D2D1_FIGURE_BEGIN_FILLED);
            arc(point(end, cap), ModeBar::RADIUS + cap, true);
            arc(point(end, -cap), cap, true);
            arc(point(start, -cap), ModeBar::RADIUS - cap, false);
            arc(point(start, cap), cap, true);
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            sink.Close()?;
            Ok(path)
        }
    }

    fn tab_label(&self, bar: ModeBar, distance: f32, text: &str) -> Result<()> {
        let (x, y) = bar.point(distance, 0.);
        let (sin, cos) = (distance / ModeBar::RADIUS).sin_cos();
        unsafe {
            let mut original = Matrix3x2::default();
            self.rt.GetTransform(&mut original);
            let scale = original.M11;
            self.rt.SetTransform(&Matrix3x2 {
                M11: scale * cos,
                M12: scale * sin,
                M21: -scale * sin,
                M22: scale * cos,
                M31: original.M31 + x * scale,
                M32: original.M32 + y * scale,
            });
            let result = self.text([-50., -11., 100., 22.], text, 12.5, 0xffffff, true, true);
            self.rt.SetTransform(&original);
            result
        }
    }

    pub fn mode_bar(&self, bar: ModeBar, t: f32, dark: bool) -> Result<()> {
        let end = ModeBar::END;
        let split = ModeBar::SPLIT;
        let track = self.capsule_arc(bar, -end, end, ModeBar::CAP)?;
        let top = bar.point(0., ModeBar::CAP).1;
        let glass = self.linear(
            [0., top, 0., 43.],
            &self.stops([
                (0., 0x757eb1, 0.96),
                (0.32, 0x373a65, 0.95),
                (0.74, 0x202044, 0.96),
                (1., 0x505486, 0.96),
            ])?,
        )?;
        let rim = self.gradient([0., top, 0., 43.], [0xe3edff, 0x93a4dc])?;
        unsafe {
            self.rt.FillGeometry(&track, &glass, None);
            if !dark {
                self.rt
                    .DrawGeometry(&track, &self.brush(0x1d254a)?, 2., None);
            }
            self.rt.DrawGeometry(&track, &rim, 0.9, None);
        }
        let (x1, y1) = bar.point(split, 7.);
        let (x2, y2) = bar.point(split, -7.);
        self.line(&[(x1, y1), (x2, y2)], 0.8, 0x9ca6c8)?;
        // Let the leading edge move first as the pill glides across the divider.
        let stretch = 4. * t * (1. - t) * 7.;
        let left = -end + (split + 14. + end) * t - stretch;
        let right = split - 14. + (end - split + 14.) * t + stretch;
        let pill = self.capsule_arc(bar, left, right, 11.6)?;
        let blue = self.linear(
            [0., top + 2., 0., 32.],
            &self.stops([
                (0., 0x67d9ff, 1.),
                (0.28, 0x277aff, 1.),
                (0.78, 0x183ddd, 1.),
                (1., 0x326fff, 1.),
            ])?,
        )?;
        unsafe {
            self.rt.FillGeometry(&pill, &blue, None);
            self.rt
                .DrawGeometry(&pill, &self.brush(0x6fbaff)?, 0.9, None);
        }
        self.tab_label(bar, (-end + split - 14.) * 0.5, "Конвертация")?;
        self.tab_label(bar, (end + split + 14.) * 0.5, "Сжатие")
    }
}

use crate::imaging::{self, Thumbnail};
use anyhow::{ensure, Result};
use std::ptr::{null, null_mut};
use windows::{
    core::w,
    Win32::{
        Foundation::*,
        Graphics::{
            Direct2D::{Common::*, *},
            DirectWrite::*,
            Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
            Gdi::*,
            Imaging::*,
        },
        UI::WindowsAndMessaging::*,
    },
};
use windows_numerics::{Matrix3x2, Vector2};

pub type Box2 = [f32; 4];
pub fn inside([x, y, w, h]: Box2, px: f32, py: f32) -> bool {
    (x..x + w).contains(&px) && (y..y + h).contains(&py)
}
fn rect([x, y, w, h]: Box2) -> D2D_RECT_F {
    D2D_RECT_F {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    }
}
fn rounded(b: Box2, radius: f32) -> D2D1_ROUNDED_RECT {
    D2D1_ROUNDED_RECT {
        rect: rect(b),
        radiusX: radius,
        radiusY: radius,
    }
}
fn pt(x: f32, y: f32) -> Vector2 {
    Vector2 { X: x, Y: y }
}
fn rgb(color: u32) -> D2D1_COLOR_F {
    let [_, r, g, b] = color.to_be_bytes();
    D2D1_COLOR_F {
        r: r as f32 / 255.,
        g: g as f32 / 255.,
        b: b as f32 / 255.,
        a: 1.,
    }
}
const FORMAT: D2D1_PIXEL_FORMAT = D2D1_PIXEL_FORMAT {
    format: DXGI_FORMAT_B8G8R8A8_UNORM,
    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
};

#[cfg(test)]
thread_local! {
    pub static FRAME_TIMES: std::cell::RefCell<Vec<std::time::Instant>> = const { std::cell::RefCell::new(Vec::new()) };
}

pub struct Canvas {
    pub width: u32,
    pub height: u32,
    scale: f32,
    surface: IWICBitmap,
    output: WindowBuffer,
    factory: ID2D1Factory,
    write: IDWriteFactory,
    rt: ID2D1RenderTarget,
}
impl Canvas {
    pub fn new(width: f32, height: f32, scale: f32) -> Result<Self> {
        let (width, height) = (
            (width * scale).ceil() as u32,
            (height * scale).ceil() as u32,
        );
        unsafe {
            let surface = imaging::factory()?.CreateBitmap(
                width,
                height,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapCacheOnLoad,
            )?;
            let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let write = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let props = D2D1_RENDER_TARGET_PROPERTIES {
                pixelFormat: FORMAT,
                dpiX: 96. * scale,
                dpiY: 96. * scale,
                ..Default::default()
            };
            let rt = factory.CreateWicBitmapRenderTarget(&surface, &props)?;
            rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);

            Ok(Self {
                width,
                height,
                scale,
                surface,
                output: WindowBuffer::new(width, height)?,
                factory,
                write,
                rt,
            })
        }
    }
    pub fn begin(&self) {
        unsafe {
            self.rt.BeginDraw();
            self.transform(0., 0., 1.);
            self.rt.Clear(None);
        }
    }

    pub fn finish(&self) -> Result<()> {
        unsafe {
            self.rt.EndDraw(None, None)?;
        }
        Ok(())
    }
    // Clear only the animated patch, including its previous alpha. Drawing
    // a translucent bitmap repeatedly over the last frame would leave trails.
    pub fn repaint(&self, area: Box2, paint: impl FnOnce() -> Result<()>) -> Result<()> {
        unsafe {
            self.rt.BeginDraw();
            self.transform(0., 0., 1.);
            self.rt
                .PushAxisAlignedClip(&rect(area), D2D1_ANTIALIAS_MODE_ALIASED);
            self.rt.Clear(None);
            let result = paint();
            self.rt.PopAxisAlignedClip();
            self.finish()?;
            result
        }
    }
    pub fn transform(&self, x: f32, y: f32, s: f32) {
        unsafe {
            self.rt.SetTransform(&Matrix3x2 {
                M11: s,
                M22: s,
                M31: x,
                M32: y,
                ..Default::default()
            })
        }
    }
    pub fn zoom(&self, scale: f32, paint: impl FnOnce() -> Result<()>) -> Result<()> {
        if scale == 1. {
            return paint();
        }
        unsafe {
            let mut original = Matrix3x2::default();
            self.rt.GetTransform(&mut original);
            self.transform(original.M31, original.M32, original.M11 * scale);
            let result = paint();
            self.rt.SetTransform(&original);
            result
        }
    }

    // Zero alpha lets the mouse reach Explorer through a layered window.
    // The tiny backing belongs only to the live selector, outside its fade layer.
    pub fn input_area(&self, options: Option<Box2>) -> Result<()> {
        unsafe {
            let brush = self.rt.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    a: 1. / 255.,
                    ..Default::default()
                },
                None,
            )?;
            self.rt.FillEllipse(
                &D2D1_ELLIPSE {
                    point: pt(0., 0.),
                    radiusX: 106.,
                    radiusY: 106.,
                },
                &brush,
            );
            if let Some(area) = options {
                self.rt.FillRectangle(&rect(area), &brush);
            }
        }
        Ok(())
    }

    pub fn opacity(&self, alpha: f32, paint: impl FnOnce() -> Result<()>) -> Result<()> {
        if alpha >= 1. {
            return paint();
        }
        if alpha <= 0. {
            return Ok(());
        }
        unsafe {
            let layer = self.rt.CreateLayer(None)?;
            let params = D2D1_LAYER_PARAMETERS {
                contentBounds: rect([-2048., -2048., 4096., 4096.]),
                opacity: alpha,
                ..Default::default()
            };
            self.rt.PushLayer(&params, &layer);
            let result = paint();
            self.rt.PopLayer();
            result
        }
    }

    // Snapshot once for each settings transition. Only transform the bitmap
    // while moving, without laying out the text again on each timer tick.
    pub fn snapshot(&self) -> Result<ID2D1Bitmap> {
        Ok(unsafe { self.rt.CreateBitmapFromWicBitmap(&self.surface, None)? })
    }
    pub fn draw_snapshot(
        &self,
        bitmap: &ID2D1Bitmap,
        scale: f32,
        down: f32,
        alpha: f32,
    ) -> Result<()> {
        self.begin();
        self.blit(bitmap, scale, down, alpha);
        self.finish()
    }

    pub fn blit(&self, bitmap: &ID2D1Bitmap, scale: f32, down: f32, alpha: f32) {
        unsafe {
            let size = self.rt.GetSize();
            let (w, h) = (size.width, size.height);
            let b = rect([
                w * (1. - scale) / 2.,
                h * ((1. - scale) / 2. + down),
                w * scale,
                h * scale,
            ]);
            self.rt.DrawBitmap(
                bitmap,
                Some(&b),
                alpha,
                D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                None,
            );
        }
    }

    fn brush(&self, c: u32) -> Result<ID2D1SolidColorBrush> {
        Ok(unsafe { self.rt.CreateSolidColorBrush(&rgb(c), None)? })
    }
    fn stops<const N: usize>(
        &self,
        stops: [(f32, u32, f32); N],
    ) -> Result<ID2D1GradientStopCollection> {
        let stops = stops.map(|(position, color, a)| D2D1_GRADIENT_STOP {
            position,
            color: D2D1_COLOR_F { a, ..rgb(color) },
        });
        unsafe {
            Ok(self.rt.CreateGradientStopCollection(
                &stops,
                D2D1_GAMMA_2_2,
                D2D1_EXTEND_MODE_CLAMP,
            )?)
        }
    }
    fn linear(
        &self,
        [x, y, w, h]: Box2,
        stops: &ID2D1GradientStopCollection,
    ) -> Result<ID2D1LinearGradientBrush> {
        unsafe {
            Ok(self.rt.CreateLinearGradientBrush(
                &D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                    startPoint: pt(x, y),
                    endPoint: pt(x + w, y + h),
                },
                None,
                stops,
            )?)
        }
    }
    fn gradient(&self, b: Box2, [a, z]: [u32; 2]) -> Result<ID2D1LinearGradientBrush> {
        self.linear(b, &self.stops([(0., a, 1.), (1., z, 1.)])?)
    }
    // Axis is an origin and a direction in DIPs, independent of the clip shape.
    // A positive stroke paints just the rim, preserving the surface underneath.
    pub fn shade<const N: usize>(
        &self,
        b: Box2,
        radius: f32,
        axis: Box2,
        stops: [(f32, u32, f32); N],
        stroke: f32,
    ) -> Result<()> {
        let brush = self.linear(axis, &self.stops(stops)?)?;
        let shape = rounded(b, radius);
        unsafe {
            if stroke > 0. {
                self.rt.DrawRoundedRectangle(&shape, &brush, stroke, None);
            } else {
                self.rt.FillRoundedRectangle(&shape, &brush);
            }
        }
        Ok(())
    }
    pub fn glow(
        &self,
        b: Box2,
        radius: f32,
        [x, y, rx, ry]: Box2,
        color: u32,
        alpha: f32,
    ) -> Result<()> {
        let stops = self.stops([
            (0., color, alpha),
            (0.55, color, alpha * 0.36),
            (1., color, 0.),
        ])?;
        unsafe {
            let brush = self.rt.CreateRadialGradientBrush(
                &D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
                    center: pt(x, y),
                    radiusX: rx,
                    radiusY: ry,
                    ..Default::default()
                },
                None,
                &stops,
            )?;
            // Don't evaluate a small corner reflection over the entire window.
            self.rt.PushAxisAlignedClip(
                &rect([x - rx, y - ry, 2. * rx, 2. * ry]),
                D2D1_ANTIALIAS_MODE_ALIASED,
            );
            self.rt.FillRoundedRectangle(&rounded(b, radius), &brush);
            self.rt.PopAxisAlignedClip();
        }
        Ok(())
    }
    pub fn panel(&self, b: Box2, r: f32, colors: [u32; 2], line: u32) -> Result<()> {
        let shape = rounded(b, r);
        unsafe {
            self.rt
                .FillRoundedRectangle(&shape, &self.gradient(b, colors)?);
            if line != 0 {
                self.rt
                    .DrawRoundedRectangle(&shape, &self.brush(line)?, 1., None);
            }
        }
        Ok(())
    }
    pub fn line(&self, points: &[(f32, f32)], width: f32, color: u32) -> Result<()> {
        let brush = self.brush(color)?;
        for p in points.windows(2) {
            unsafe {
                self.rt
                    .DrawLine(pt(p[0].0, p[0].1), pt(p[1].0, p[1].1), &brush, width, None);
            }
        }
        Ok(())
    }
    pub fn text(
        &self,
        b: Box2,
        text: &str,
        size: f32,
        color: u32,
        center: bool,
        bold: bool,
    ) -> Result<()> {
        unsafe {
            let format = self.write.CreateTextFormat(
                w!("Segoe UI"),
                None,
                if bold {
                    DWRITE_FONT_WEIGHT_BOLD
                } else {
                    DWRITE_FONT_WEIGHT_NORMAL
                },
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                w!("ru-RU"),
            )?;
            format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            if center {
                format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
            }
            format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            self.rt.DrawText(
                &text.encode_utf16().collect::<Vec<_>>(),
                &format,
                &rect(b),
                &self.brush(color)?,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        }
        Ok(())
    }
    pub fn petal(&self, x: f32, y: f32, expansion: f32, colors: [u32; 2], edge: u32) -> Result<()> {
        let s = 1. + 0.12 * expansion;
        let p = |a: f32, b: f32| {
            let d = 63. + 6. * expansion + (a - 42.) * s;
            pt(d * x - (b - 40.) * s * y, d * y + (b - 40.) * s * x)
        };
        unsafe {
            let path = self.factory.CreatePathGeometry()?;
            let sink = path.Open()?;
            sink.BeginFigure(p(1., 40.), D2D1_FIGURE_BEGIN_FILLED);
            sink.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT {
                point1: p(1., 30.),
                point2: p(14., 23.),
            });
            sink.AddLine(p(48., 5.));
            sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                point1: p(69., -6.),
                point2: p(83., 11.),
                point3: p(83., 40.),
            });
            sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                point1: p(83., 69.),
                point2: p(69., 86.),
                point3: p(48., 75.),
            });
            sink.AddLine(p(14., 57.));
            sink.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT {
                point1: p(1., 50.),
                point2: p(1., 40.),
            });
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            sink.Close()?;
            self.rt.FillGeometry(
                &path,
                &self.gradient([x * 63. - 16., y * 63. - 40., 32., 80.], colors)?,
                None,
            );
            self.rt.DrawGeometry(&path, &self.brush(edge)?, 1.4, None);
        }
        Ok(())
    }
    pub fn thumbnail(&self, img: &Thumbnail) -> Result<()> {
        ensure!(
            img.data.len() == (img.width * img.height * 4) as usize,
            "Неверная миниатюра"
        );
        unsafe {
            let bitmap = self.rt.CreateBitmap(
                D2D_SIZE_U {
                    width: img.width,
                    height: img.height,
                },
                Some(img.data.as_ptr().cast()),
                img.width * 4,
                &D2D1_BITMAP_PROPERTIES {
                    pixelFormat: FORMAT,
                    dpiX: 96.,
                    dpiY: 96.,
                },
            )?;
            let brush = self.rt.CreateBitmapBrush(&bitmap, None, None)?;
            let s = 48. / img.width.min(img.height) as f32;
            brush.SetTransform(&Matrix3x2 {
                M11: s,
                M22: s,
                M31: -(img.width as f32) * s / 2.,
                M32: -(img.height as f32) * s / 2.,
                ..Default::default()
            });
            self.rt.FillEllipse(
                &D2D1_ELLIPSE {
                    point: pt(0., 0.),
                    radiusX: 23.,
                    radiusY: 23.,
                },
                &brush,
            );
        }
        Ok(())
    }

    pub fn present(&self, hwnd: HWND, pos: POINT) -> Result<()> {
        self.output.present(&self.surface, hwnd, pos, false, None)
    }

    pub fn present_patch(&self, hwnd: HWND, pos: POINT, [x, y, w, h]: Box2) -> Result<()> {
        let dirty = RECT {
            left: (x * self.scale).floor().max(0.) as i32,
            top: (y * self.scale).floor().max(0.) as i32,
            right: ((x + w) * self.scale).ceil().min(self.width as f32) as i32,
            bottom: ((y + h) * self.scale).ceil().min(self.height as f32) as i32,
        };
        if dirty.left >= dirty.right || dirty.top >= dirty.bottom {
            return Ok(());
        }
        self.output
            .present(&self.surface, hwnd, pos, false, Some(dirty))
    }

    // The host window owns hit-testing, while the actual settings pixels
    // are presented above its clipped backdrop as a separate child layer.
    pub fn present_mask(&self, hwnd: HWND, pos: POINT) -> Result<()> {
        self.output.present(&self.surface, hwnd, pos, true, None)
    }

    #[cfg(test)]
    pub fn pixels(&self) -> Result<Vec<u8>> {
        let mut bytes = vec![0; (self.width * self.height * 4) as usize];
        unsafe {
            self.surface
                .CopyPixels(null(), self.width * 4, &mut bytes)?
        }
        for p in bytes.as_chunks_mut::<4>().0 {
            p.swap(0, 2)
        }
        Ok(bytes)
    }
}

// A top-down DIB and a memory DC live for the lifetime of one presentation
// surface. Reusing these avoids allocating and clearing megabytes per frame.
struct WindowBuffer {
    size: SIZE,
    dc: HDC,
    bmp: HBITMAP,
    previous: HGDIOBJ,
    bits: *mut u8,
}

impl WindowBuffer {
    fn new(width: u32, height: u32) -> Result<Self> {
        let size = SIZE {
            cx: width as i32,
            cy: height as i32,
        };
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: size.cx,
                biHeight: -size.cy,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        unsafe {
            let mut bits = null_mut();
            let bmp = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
            let dc = CreateCompatibleDC(None);
            let previous = SelectObject(dc, bmp.into());

            if dc.is_invalid() || previous.is_invalid() {
                let _ = DeleteDC(dc);
                let _ = DeleteObject(bmp.into());
                anyhow::bail!("Не удалось создать графический буфер Bloom.");
            }
            Ok(Self {
                size,
                dc,
                bmp,
                previous,
                bits: bits.cast(),
            })
        }
    }
    fn present(
        &self,
        surface: &IWICBitmap,
        hwnd: HWND,
        pos: POINT,
        mask: bool,
        dirty: Option<RECT>,
    ) -> Result<()> {
        unsafe {
            let stride = self.size.cx as u32 * 4;
            // Both buffers are premultiplied BGRA, with no row padding.
            // CopyPixels finishes before the DIB is submitted to the window.
            let pixels =
                std::slice::from_raw_parts_mut(self.bits, stride as usize * self.size.cy as usize);
            if let Some(area) = dirty {
                let src = WICRect {
                    X: area.left,
                    Y: area.top,
                    Width: area.right - area.left,
                    Height: area.bottom - area.top,
                };
                let start = area.top as usize * stride as usize + area.left as usize * 4;
                surface.CopyPixels(&src, stride, &mut pixels[start..])?;
            } else {
                surface.CopyPixels(null(), stride, pixels)?;
            }
            if mask {
                for pixel in pixels.as_chunks_mut::<4>().0 {
                    *pixel = [0, 0, 0, u8::from(pixel[3] != 0)];
                }
            }
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let origin = POINT::default();
            let submitted = dirty.is_some_and(|area| {
                UpdateLayeredWindowIndirect(
                    hwnd,
                    &UPDATELAYEREDWINDOWINFO {
                        cbSize: size_of::<UPDATELAYEREDWINDOWINFO>() as u32,
                        pptDst: &pos,
                        psize: &self.size,
                        hdcSrc: self.dc,
                        pptSrc: &origin,
                        pblend: &blend,
                        dwFlags: ULW_ALPHA,
                        prcDirty: &area,
                        ..Default::default()
                    },
                )
                .as_bool()
            });
            if !submitted {
                UpdateLayeredWindow(
                    hwnd,
                    None,
                    Some(&pos),
                    Some(&self.size),
                    Some(self.dc),
                    Some(&origin),
                    COLORREF(0),
                    Some(&blend),
                    ULW_ALPHA,
                )?;
            }
            #[cfg(test)]
            if !mask {
                FRAME_TIMES.with(|times| times.borrow_mut().push(std::time::Instant::now()));
            }
        }
        Ok(())
    }
}
impl Drop for WindowBuffer {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.previous);
            let _ = DeleteDC(self.dc);
            let _ = DeleteObject(self.bmp.into());
        }
    }
}

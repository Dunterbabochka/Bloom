//! Only DWM samples the desktop. The same Direct2D material and compositor
//! reflection sit above the rounded host brush on Windows 10 and 11.
use super::{CARDS, HEADER, HEIGHT, WIDTH, WINDOW_RADIUS};
use crate::canvas::Canvas;
mod host;
use host::Host;
use windows::{
    core::{w, Interface, Result},
    System::DispatcherQueueController,
    Win32::{
        Foundation::{HWND, POINT},
        System::{
            LibraryLoader::GetModuleHandleW,
            WinRT::{
                Composition::ICompositorDesktopInterop, CreateDispatcherQueueController,
                DispatcherQueueOptions, DQTAT_COM_STA, DQTYPE_THREAD_CURRENT,
            },
        },
        UI::{
            Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW},
            Input::KeyboardAndMouse::{TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT},
            WindowsAndMessaging::*,
        },
    },
    UI::{
        Color,
        Composition::{
            CompositionMappingMode, CompositionRadialGradientBrush, Compositor,
            Desktop::DesktopWindowTarget, SpriteVisual,
        },
    },
};
use windows_numerics::{Vector2, Vector3};

fn preferred() -> bool {
    let mut contrast = HIGHCONTRASTW {
        cbSize: size_of::<HIGHCONTRASTW>() as u32,
        ..Default::default()
    };
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            contrast.cbSize,
            Some((&raw mut contrast).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    ok.is_ok()
        && !contrast.dwFlags.contains(HCF_HIGHCONTRASTON)
        && crate::prefs::dword(
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("EnableTransparency"),
        ) != Some(0)
}

#[derive(Default)]
pub(super) struct Backdrop {
    glass: Option<Glass>,
    // A dispatcher belongs to the UI thread, not to an individual opening.
    queue: Option<DispatcherQueueController>,
}

impl Backdrop {
    pub(super) fn prepare(&mut self, hwnd: HWND, scale: f32, lite: bool) -> bool {
        if lite || !preferred() {
            self.clear();
            log_event!("GLASS opaque lite={lite}");
            return false;
        }
        let animate = crate::motion::enabled();
        if self.glass.as_ref().is_some_and(|g| {
            g.scale == scale && g.light.is_some() == animate && g.content.is_some()
        }) {
            return true;
        }
        self.clear();
        let host = Host::new(hwnd);
        if host.is_some() || animate {
            match Glass::new(hwnd, scale, &mut self.queue, host, animate) {
                Ok(scene) => self.glass = Some(scene),
                Err(e) => log_event!("GLASS unavailable: {e}"),
            }
        }
        let live = self.glass.as_ref().is_some_and(|g| g.content.is_some());
        log_event!("GLASS live={live} scale={scale} animate={animate}");
        live
    }

    pub(super) fn clear(&mut self) {
        self.glass = None;
    }

    // The reflection follows the pointer on the compositor. Moving over
    // a card doesn't require a new WIC bitmap or a repaint timer.
    pub(super) fn pointer(&mut self, hwnd: HWND, point: Option<POINT>) {
        let Some(g) = &mut self.glass else { return };
        let Some(light) = &g.light else { return };
        if point.is_some() && !g.tracking {
            g.tracking = unsafe {
                TrackMouseEvent(&mut TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    ..Default::default()
                })
                .is_ok()
            };
        }
        let center = match point {
            Some(p) => Vector2 {
                X: p.x as f32,
                Y: p.y as f32,
            },
            None => {
                g.tracking = false;
                OFFSCREEN
            }
        };
        let _ = light.SetEllipseCenter(center);
    }

    pub(super) fn foreground(&self, hwnd: HWND, pos: POINT) -> (HWND, POINT) {
        match self.glass.as_ref().and_then(|g| g.content) {
            Some(child) => (child, POINT::default()),
            None => (hwnd, pos),
        }
    }

    pub(super) fn present(
        &self,
        hwnd: HWND,
        canvas: &Canvas,
        pos: POINT,
        scale: f32,
        opacity: f32,
    ) -> anyhow::Result<()> {
        if let Some(glass) = &self.glass {
            glass.visual.SetScale(Vector3 {
                X: scale,
                Y: scale,
                Z: 1.,
            })?;
            glass.visual.SetOpacity(opacity)?;
        }
        let (hwnd, pos) = self.foreground(hwnd, pos);
        canvas.present(hwnd, pos)
    }
}

impl Drop for Backdrop {
    fn drop(&mut self) {
        self.clear();
        if let Some(queue) = self.queue.take() {
            let _ = queue.ShutdownQueueAsync();
        }
    }
}

struct Glass {
    target: DesktopWindowTarget,
    visual: SpriteVisual,
    content: Option<HWND>,
    _host: Option<Host>,
    scale: f32,
    light: Option<CompositionRadialGradientBrush>,
    tracking: bool,
}

const OFFSCREEN: Vector2 = Vector2 {
    X: -2000.,
    Y: -2000.,
};

fn reflection(
    comp: &Compositor,
    visual: &SpriteVisual,
    scale: f32,
) -> Result<CompositionRadialGradientBrush> {
    let light = comp.CreateRadialGradientBrush()?;
    light.SetMappingMode(CompositionMappingMode::Absolute)?;
    light.SetEllipseRadius(Vector2 {
        X: 160. * scale,
        Y: 120. * scale,
    })?;
    light.SetEllipseCenter(OFFSCREEN)?;
    let stops = light.ColorStops()?;
    for (offset, alpha) in [(0., 235), (0.5, 102), (1., 0)] {
        stops.Append(&comp.CreateColorGradientStopWithOffsetAndColor(
            offset,
            Color {
                A: alpha,
                R: 215,
                G: 231,
                B: 255,
            },
        )?)?;
    }
    let contours = comp.CreateShapeVisual()?;
    contours.SetSize(visual.Size()?)?;
    for ([x, y, w, h], radius) in CARDS.into_iter().map(|b| (b, 20.)).chain([
        (HEADER, 29.),
        ([1., 1., WIDTH - 2., HEIGHT - 2.], WINDOW_RADIUS),
    ]) {
        let radius = radius * scale;
        let path = comp.CreateRoundedRectangleGeometry()?;
        path.SetSize(Vector2 {
            X: w * scale,
            Y: h * scale,
        })?;
        path.SetOffset(Vector2 {
            X: x * scale,
            Y: y * scale,
        })?;
        path.SetCornerRadius(Vector2 {
            X: radius,
            Y: radius,
        })?;
        let border = comp.CreateSpriteShapeWithGeometry(&path)?;
        border.SetStrokeBrush(&light)?;
        border.SetStrokeThickness(2.4 * scale)?;
        contours.Shapes()?.Append(&border)?;
    }
    visual.Children()?.InsertAtTop(&contours)?;
    Ok(light)
}

impl Glass {
    fn new(
        hwnd: HWND,
        scale: f32,
        queue: &mut Option<DispatcherQueueController>,
        host: Option<Host>,
        animate: bool,
    ) -> Result<Self> {
        unsafe {
            if queue.is_none() {
                *queue = Some(CreateDispatcherQueueController(DispatcherQueueOptions {
                    dwSize: size_of::<DispatcherQueueOptions>() as u32,
                    threadType: DQTYPE_THREAD_CURRENT,
                    apartmentType: DQTAT_COM_STA,
                })?);
            }
            let comp = Compositor::new()?;
            let interop: ICompositorDesktopInterop = comp.cast()?;
            let visual = comp.CreateSpriteVisual()?;
            let bounds = Vector2 {
                X: WIDTH * scale,
                Y: HEIGHT * scale,
            };
            visual.SetSize(bounds)?;
            // Use the same bottom-centre pivot as Canvas::draw_snapshot.
            visual.SetCenterPoint(Vector3 {
                X: bounds.X * 0.5,
                Y: bounds.Y,
                Z: 0.,
            })?;
            let shape = comp.CreateRoundedRectangleGeometry()?;
            let radius = WINDOW_RADIUS * scale;
            shape.SetOffset(Vector2 { X: scale, Y: scale })?;
            shape.SetSize(Vector2 {
                X: bounds.X - 2. * scale,
                Y: bounds.Y - 2. * scale,
            })?;
            shape.SetCornerRadius(Vector2 {
                X: radius,
                Y: radius,
            })?;
            visual.SetClip(&comp.CreateGeometricClipWithGeometry(&shape)?)?;
            if host.is_some() {
                visual.SetBrush(&comp.CreateHostBackdropBrush()?)?;
            }
            let light = if animate {
                reflection(&comp, &visual, scale).ok()
            } else {
                None
            };
            let target = interop.CreateDesktopWindowTarget(hwnd, false)?;
            target.SetRoot(&visual)?;
            // The desktop target sits above normal HWND pixels but below
            // child windows. Keep the text out of the backdrop brush.
            let content = if host.is_some() {
                Some(CreateWindowExW(
                    WS_EX_LAYERED | WS_EX_TRANSPARENT,
                    super::CLASS,
                    None,
                    WS_CHILD | WS_DISABLED | WS_VISIBLE,
                    0,
                    0,
                    1,
                    1,
                    Some(hwnd),
                    None,
                    Some(GetModuleHandleW(None)?.into()),
                    None,
                )?)
            } else {
                None
            };
            Ok(Self {
                target,
                visual,
                content,
                _host: host,
                scale,
                light,
                tracking: false,
            })
        }
    }
}

impl Drop for Glass {
    fn drop(&mut self) {
        if let Some(content) = self.content {
            unsafe {
                let _ = DestroyWindow(content);
            }
        }
        let _ = self.target.Close();
    }
}

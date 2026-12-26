//! Grant the compositor access to the host backdrop while the scene exists.
//! Both routes feed CreateHostBackdropBrush. A whole-window acrylic accent
//! would also blur transparent pixels beyond our animated rounded clip.
use windows::{
    core::{s, w, BOOL},
    Win32::{
        Foundation::HWND,
        Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_HOSTBACKDROPBRUSH},
        System::LibraryLoader::{GetModuleHandleW, GetProcAddress},
    },
};

const WCA_ACCENT_POLICY: u32 = 19;
const ACCENT_ENABLE_HOSTBACKDROP: u32 = 5;

#[repr(C)]
struct AccentPolicy {
    state: u32,
    flags: u32,
    gradient_color: u32,
    animation_id: u32,
}

#[repr(C)]
struct Attribute {
    kind: u32,
    data: *const AccentPolicy,
    size: usize,
}

type SetAttribute = unsafe extern "system" fn(HWND, *const Attribute) -> BOOL;

pub(super) struct Host {
    hwnd: HWND,
    legacy: Option<SetAttribute>,
}

impl Host {
    pub(super) fn new(hwnd: HWND) -> Option<Self> {
        #[cfg(test)]
        let force_legacy = std::env::var_os("BLOOM_TEST_LEGACY").is_some();
        #[cfg(not(test))]
        let force_legacy = false;
        if !force_legacy && Self::set(hwnd, None, true) {
            log_event!("GLASS host=DWM");
            return Some(Self { hwnd, legacy: None });
        }
        unsafe {
            // user32 is already loaded for the lifetime of our window. Do
            // not make an optional legacy export a startup dependency.
            let proc = GetProcAddress(
                GetModuleHandleW(w!("user32.dll")).ok()?,
                s!("SetWindowCompositionAttribute"),
            )?;
            let legacy = Some(std::mem::transmute::<
                unsafe extern "system" fn() -> isize,
                SetAttribute,
            >(proc));
            if !Self::set(hwnd, legacy, true) {
                return None;
            }
            log_event!("GLASS host=AccentPolicy");
            Some(Self { hwnd, legacy })
        }
    }

    fn set(hwnd: HWND, legacy: Option<SetAttribute>, enable: bool) -> bool {
        let Some(set_attribute) = legacy else {
            let enabled = i32::from(enable);
            return unsafe {
                DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_USE_HOSTBACKDROPBRUSH,
                    (&raw const enabled).cast(),
                    size_of_val(&enabled) as u32,
                )
            }
            .is_ok();
        };
        let policy = AccentPolicy {
            state: if enable {
                ACCENT_ENABLE_HOSTBACKDROP
            } else {
                0
            },
            flags: 0,
            gradient_color: 0,
            animation_id: 0,
        };
        let attr = Attribute {
            kind: WCA_ACCENT_POLICY,
            data: &policy,
            size: size_of::<AccentPolicy>(),
        };
        unsafe { set_attribute(hwnd, &attr) }.as_bool()
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        Self::set(self.hwnd, self.legacy, false);
    }
}

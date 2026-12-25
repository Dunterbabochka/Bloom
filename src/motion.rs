use std::time::Duration;
use windows::{core::BOOL, Win32::UI::WindowsAndMessaging::*};

// Query at the start of a transition, never on every animation frame.
pub fn enabled() -> bool {
    let mut enabled = BOOL::default();
    unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some((&mut enabled as *mut BOOL).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
        .is_ok()
            && enabled.as_bool()
    }
}

pub fn windows_enabled() -> bool {
    let mut info = ANIMATIONINFO {
        cbSize: size_of::<ANIMATIONINFO>() as u32,
        iMinAnimate: 0,
    };
    enabled()
        && unsafe {
            SystemParametersInfoW(
                SPI_GETANIMATION,
                info.cbSize,
                Some((&mut info as *mut ANIMATIONINFO).cast()),
                SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
            )
            .is_ok()
                && info.iMinAnimate != 0
        }
}

pub fn fraction(elapsed: Duration, ms: u64) -> f32 {
    (elapsed.as_secs_f32() / Duration::from_millis(ms).as_secs_f32()).min(1.)
}

pub fn out(t: f32) -> f32 {
    1. - (1. - t).powi(3)
}

// Reversible travel for hover changes. Going back across a seam midway
// through the animation continues from the petal's current size.
#[derive(Default, Clone, Copy)]
pub struct Hover(f32);

impl Hover {
    pub fn advance(&mut self, active: bool, elapsed: Duration, animate: bool) -> bool {
        self.advance_over(active, elapsed, animate, 120)
    }
    pub fn advance_over(
        &mut self,
        active: bool,
        elapsed: Duration,
        animate: bool,
        ms: u64,
    ) -> bool {
        let was = self.0;
        let step = if animate { fraction(elapsed, ms) } else { 1. };
        self.0 = (was + if active { step } else { -step }).clamp(0., 1.);
        self.0 != was
    }
    pub fn moving(self, active: bool) -> bool {
        self.0 != if active { 1. } else { 0. }
    }
    pub fn amount(self) -> f32 {
        self.0 * self.0 * (3. - 2. * self.0)
    }
}

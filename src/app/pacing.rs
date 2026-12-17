use super::*;
use windows::Win32::System::Threading::{
    CreateWaitableTimerExW, SetWaitableTimer, CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, INFINITE,
    TIMER_ALL_ACCESS,
};

// A WM_TIMER at 16 ms can take two Windows clock ticks. Use a one-shot
// waitable timer only during motion. Do not change global timer resolution.
pub(super) struct FrameClock {
    timer: Option<HANDLE>,
    target: Option<HWND>,
    period: Duration,
    due: Instant,
    armed: bool,
    after_frame: bool,
}

fn display_period(hwnd: HWND) -> Duration {
    unsafe {
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        let mut mode = DEVMODEW {
            dmSize: size_of::<DEVMODEW>() as u16,
            ..Default::default()
        };
        let hz = if GetMonitorInfoW(monitor, &mut info.monitorInfo).as_bool()
            && EnumDisplaySettingsW(
                PCWSTR(info.szDevice.as_ptr()),
                ENUM_CURRENT_SETTINGS,
                &mut mode,
            )
            .as_bool()
            && mode.dmDisplayFrequency >= 24
        {
            mode.dmDisplayFrequency
        } else {
            60
        };
        Duration::from_secs_f64(1.0 / hz.min(360) as f64)
    }
}

impl FrameClock {
    pub(super) fn new() -> Self {
        let timer = unsafe {
            CreateWaitableTimerExW(
                None,
                None,
                CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,
                TIMER_ALL_ACCESS.0,
            )
            .ok()
        };
        Self {
            timer,
            target: None,
            period: Duration::ZERO,
            due: Instant::now(),
            armed: false,
            after_frame: false,
        }
    }

    fn wait(&mut self, remaining: Duration) -> Result<()> {
        unsafe {
            if let Some(handle) = self.timer {
                if !self.armed {
                    let relative = -((remaining.as_nanos() / 100).max(1) as i64);
                    self.armed = SetWaitableTimer(handle, &relative, 0, None, None, false).is_ok();
                }
            }
            // Fall back to an interruptible millisecond timeout if high-resolution
            // timers aren't available. PeekMessage drains sent messages too.
            let (handles, timeout) = if self.armed {
                (self.timer.as_slice(), INFINITE)
            } else {
                (&[][..], remaining.as_nanos().div_ceil(1_000_000) as u32)
            };
            let result = MsgWaitForMultipleObjectsEx(
                Some(handles),
                timeout,
                QS_ALLINPUT,
                MWMO_INPUTAVAILABLE,
            );
            if result == WAIT_FAILED {
                return Err(windows::core::Error::from_thread().into());
            }
            if result == WAIT_OBJECT_0 {
                self.armed = false;
            }
        }
        Ok(())
    }

    pub(super) fn next(&mut self, target: Option<HWND>) -> Result<Option<MSG>> {
        let mut msg = MSG::default();
        if self.target != target {
            self.target = target;
            self.armed = false;
            if let Some(hwnd) = target {
                let start = Instant::now();
                self.period = display_period(hwnd);
                self.due = start + self.period;
            }
        }
        if target.is_none() {
            return match unsafe { GetMessageW(&mut msg, None, 0, 0) }.0 {
                -1 => Err(windows::core::Error::from_thread().into()),
                0 => Ok(None),
                _ => Ok(Some(msg)),
            };
        }
        // Even when drawing takes longer than one refresh, let input,
        // close and quit messages through before producing another frame.
        if std::mem::take(&mut self.after_frame)
            && unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() }
        {
            return Ok((msg.message != WM_QUIT).then_some(msg));
        }
        loop {
            let now = Instant::now();
            if now >= self.due {
                // Keep the cadence anchored to the previous deadline, not
                // the time taken by rendering. Never replay a backlog.
                self.due += self.period;
                if self.due <= now {
                    self.due = now + self.period;
                }
                self.armed = false;
                self.after_frame = true;
                return Ok(Some(MSG {
                    message: FRAME,
                    ..Default::default()
                }));
            }
            if unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() } {
                return Ok((msg.message != WM_QUIT).then_some(msg));
            }
            self.wait(self.due.saturating_duration_since(Instant::now()))?;
        }
    }
}

impl Drop for FrameClock {
    fn drop(&mut self) {
        if let Some(timer) = self.timer.take() {
            unsafe {
                let _ = CloseHandle(timer);
            }
        }
    }
}

#[test]
fn input_and_quit_preempt_frames() -> Result<()> {
    // A private queue keeps WM_QUIT isolated from the other Win32 tests.
    std::thread::spawn(|| -> Result<()> {
        let target = Some(HWND::default());
        let mut clock = FrameClock::new();
        clock.target = target;
        clock.period = Duration::from_millis(10);
        let now = Instant::now();
        clock.due = now - Duration::from_secs(1);
        assert_eq!(clock.next(target)?.unwrap().message, FRAME);
        assert!(clock.due > now);
        unsafe {
            PostMessageW(None, SHOW, WPARAM(0), LPARAM(0))?;
        }
        clock.due = Instant::now();
        assert_eq!(clock.next(target)?.unwrap().message, SHOW);
        assert_eq!(clock.next(target)?.unwrap().message, FRAME);
        unsafe { PostQuitMessage(0) };
        assert!(clock.next(target)?.is_none());
        Ok(())
    })
    .join()
    .unwrap()
}

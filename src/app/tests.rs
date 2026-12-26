use super::*;
use std::fs;

// Test the *composited* result: the old rectangular system blur wasn't
// visible in the Direct2D bitmap or in the per-pixel hit-test.
fn check_backdrop(app: &mut App) -> Result<()> {
    use crate::canvas::Canvas;
    use windows::Win32::Graphics::Dwm::DwmFlush;
    let pos = app.position();
    let scale = app.scale;
    let w = (WIDTH * scale).ceil() as i32;
    let h = (HEIGHT * scale).ceil() as i32;
    let paper = Canvas::new(w as f32 + 64., h as f32 + 64., 1.)?;
    paper.begin();
    paper.panel(
        [0., 0., w as f32 + 64., h as f32 + 64.],
        0.,
        [0xf0f0f0; 2],
        0,
    )?;
    for x in (0..w + 64).step_by(16) {
        paper.panel([x as f32, 0., 8., h as f32 + 64.], 0., [0x181830; 2], 0)?;
    }
    paper.finish()?;
    let flush = || unsafe {
        let start = Instant::now();
        let mut msg = MSG::default();
        while start.elapsed() < Duration::from_millis(185) {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&msg);
            }
            std::thread::sleep(Duration::from_millis(4));
        }
        let _ = DwmFlush();
    };
    unsafe {
        let under = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOOLWINDOW,
            CLASS,
            None,
            WS_POPUP,
            0,
            0,
            1,
            1,
            None,
            None,
            Some(GetModuleHandleW(None)?.into()),
            None,
        )?;
        paper.present(
            under,
            POINT {
                x: pos.x - 32,
                y: pos.y - 32,
            },
        )?;
        SetWindowPos(
            app.hwnd,
            Some(HWND_TOPMOST),
            0,
            0,
            0,
            0,
            SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
        )?;
        SetWindowPos(
            under,
            Some(app.hwnd),
            0,
            0,
            0,
            0,
            SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOMOVE | SWP_NOSIZE,
        )?;
        flush();
        let sample = |x: i32, y: i32| {
            let dc = GetDC(None);
            let value = GetPixel(dc, pos.x + x, pos.y + y).0 & 255;
            ReleaseDC(None, dc);
            value
        };
        let corners = [(1, 1), (w - 2, 1), (1, h - 2), (w - 2, h - 2)];
        for (x, y) in corners {
            ensure!(
                WindowFromPoint(POINT {
                    x: pos.x + x,
                    y: pos.y + y
                }) == under,
                "Fixture is obscured at {x},{y}"
            );
            let expected: u32 = if x % 16 < 8 { 0x18 } else { 0xf0 };
            ensure!(
                sample(x, y).abs_diff(expected) < 6,
                "Backdrop spilled at {x},{y}"
            );
        }
        let x = (449. * scale) as i32;
        let y = (290. * scale) as i32;
        let before = sample(x, y);
        // A transparent but unblurred window also changes when the paper
        // changes. The black/white stripe contrast must disappear as well.
        let stripe = (300. * scale) as i32;
        let gap = (192. * scale) as i32;
        let contrast = sample(stripe, gap).abs_diff(sample(stripe + 8, gap));
        let rim = (442. * scale) as i32;
        let edge = sample(rim, y);
        app.backdrop.pointer(app.hwnd, Some(POINT { x, y }));
        flush();
        let lit = sample(rim, y);
        eprintln!(
            "Live glass: {}, stripe contrast {contrast}, red at rim {} -> {}",
            app.settings.translucent, edge, lit
        );
        app.backdrop.pointer(app.hwnd, None);
        let petal = ((CENTER.0 + 85.) * scale) as i32;
        let center = (CENTER.1 * scale) as i32;
        let flower = sample(petal, center);
        app.settings.demo = 1;
        app.draw_preview()?;
        flush();
        let status = sample(petal, center);
        app.settings.demo = 0;
        app.draw_preview()?;
        flush();
        eprintln!(
            "Preview sample {flower} -> {status} -> {}",
            sample(petal, center)
        );
        ensure!(
            flower.abs_diff(status) > 20 && flower.abs_diff(sample(petal, center)) < 5,
            "Preview patch did not reach the window: {flower} -> {status}"
        );
        paper.begin();
        paper.panel(
            [0., 0., w as f32 + 64., h as f32 + 64.],
            0.,
            [0xffffff; 2],
            0,
        )?;
        paper.finish()?;
        paper.present(
            under,
            POINT {
                x: pos.x - 32,
                y: pos.y - 32,
            },
        )?;
        flush();
        let after = sample(x, y);
        eprintln!("Backdrop change {before} -> {after}");
        DestroyWindow(under)?;
        SetWindowPos(
            app.hwnd,
            Some(HWND_NOTOPMOST),
            0,
            0,
            0,
            0,
            SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
        )?;
        if app.settings.translucent {
            ensure!(contrast < 15, "Unblurred stripes visible through Bloom");
            ensure!(
                after > before + 12,
                "Background too opaque or blur did not update"
            );
            if crate::motion::enabled() {
                ensure!(lit > edge + 2, "No highlight at the edge");
            }
        } else {
            ensure!(
                after.abs_diff(before) < 4,
                "Opaque fallback leaked desktop colours"
            );
        }
    }
    Ok(())
}

#[test]
#[ignore = "Uses a real Win32 desktop and briefly shows the conversion wheel"]
fn native_window_and_conversion() -> Result<()> {
    let _apt = Apartment::sta()?;
    let dir = tempfile::tempdir()?;
    let input = dir.path().join("Фото.png");
    let mut enc = png::Encoder::new(fs::File::create(&input)?, 80, 40);
    enc.set_color(png::ColorType::Rgba);
    let mut writer = enc.write_header()?;
    writer.write_image_data(&[127; 80 * 40 * 4])?;
    writer.finish()?;
    let instance = HINSTANCE(unsafe { GetModuleHandleW(None)? }.0);
    let icon = unsafe { LoadIconW(Some(instance), PCWSTR(std::ptr::without_provenance(1)))? };
    let hwnd = window(instance, icon, false)?;
    let popup = window(instance, icon, true)?;
    let mut app = App {
        tools: Default::default(),
        hwnd,
        popup,
        tray: Tray::new(hwnd, icon)?,
        settings: Settings::new(Prefs::default()),
        scale: 1.,
        placed: false,
        minimized: false,
        slide: None,
        settings_canvas: None,
        backdrop: Default::default(),
        demo_start: None,
        dragging: false,
        key_id: 0,
        probe: None,
        overlay: None,
    };
    if std::env::var_os("BLOOM_CHECK_GLASS").is_some() {
        app.settings.prefs.effects = Effects::Full;
    }
    if std::env::var_os("BLOOM_TIMINGS").is_some() {
        measure_frames(&mut app, &input)?;
    }
    let end = || Instant::now() + Duration::from_secs(1);
    app.show()?;
    app.slide_tick(Instant::now() + Duration::from_millis(85))?;
    app.slide_tick(end())?;
    ensure!(app.slide.is_none() && unsafe { IsWindowVisible(hwnd).as_bool() });
    // WindowFromPoint tests the topmost window on the desktop. Windows can
    // deny SetForegroundWindow when a test runs from a background terminal.
    unsafe {
        SetWindowPos(
            hwnd,
            Some(HWND_TOPMOST),
            0,
            0,
            0,
            0,
            SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
        )?;
    }
    let pos = app.position();
    let hit = |x: f32, y: f32| unsafe {
        WindowFromPoint(POINT {
            x: pos.x + (x * app.scale).round() as i32,
            y: pos.y + (y * app.scale).round() as i32,
        })
    };
    ensure!(
        hit(449., 200.) == hwnd,
        "Click passed between settings columns"
    );
    ensure!(hit(225., 190.) == hwnd, "Click passed between cards");
    ensure!(
        hit(0., 0.) != hwnd,
        "Settings intercepted an outside corner"
    );
    let had_glass = app.settings.translucent;
    if std::env::var_os("BLOOM_CHECK_GLASS").is_some() {
        if std::env::var_os("BLOOM_TEST_LEGACY").is_some() {
            ensure!(had_glass, "Legacy test did not enable the host brush");
        }
        for theme in [Theme::Light, Theme::Dark] {
            app.settings.prefs.theme = theme;
            app.draw()?;
            check_backdrop(&mut app)?;
        }
        app.settings.prefs.theme = Theme::System;
        let effects = app.settings.prefs.effects;
        app.settings.prefs.effects = Effects::Lite;
        app.refresh_settings()?;
        ensure!(!app.settings.translucent && !app.settings.wheel.animate);
        check_backdrop(&mut app)?;
        app.hide(Destination::Tray)?;
        ensure!(app.slide.is_none() && app.settings_canvas.is_none());
        app.show()?;
        ensure!(app.slide.is_none() && !app.settings.translucent);
        app.settings.prefs.effects = effects;
        app.refresh_settings()?;
        ensure!(
            had_glass == app.settings.translucent,
            "Glass lost after lite mode"
        );
    }
    if std::env::var_os("BLOOM_TIMINGS").is_some() {
        for (name, draw) in [
            ("whole", App::draw as fn(&mut App) -> Result<()>),
            ("patch", App::draw_preview),
        ] {
            let mut times = Vec::new();
            for _ in 0..40 {
                let start = Instant::now();
                draw(&mut app)?;
                times.push(start.elapsed());
            }
            times.sort_unstable();
            eprintln!(
                "Preview {name}: median {:?}, p95 {:?}",
                times[20], times[37]
            );
        }
    }
    app.hide(Destination::Tray)?;
    app.slide_tick(Instant::now() + Duration::from_millis(60))?;
    app.show()?;
    app.slide_tick(end())?;
    ensure!(unsafe { IsWindowVisible(hwnd).as_bool() });
    app.hide(Destination::Taskbar)?;
    app.slide_tick(end())?;
    ensure!(unsafe { IsIconic(hwnd).as_bool() });
    app.show()?;
    app.slide_tick(end())?;
    ensure!(!unsafe { IsIconic(hwnd).as_bool() });
    ensure!(
        had_glass == app.settings.translucent,
        "Glass lost after restore"
    );
    app.hide(Destination::Tray)?;
    app.slide_tick(end())?;
    ensure!(!unsafe { IsWindowVisible(hwnd).as_bool() });
    ensure!(app.settings_canvas.is_none());
    let origin = app.position();
    let point = POINT {
        x: origin.x + (WIDTH * 0.5 * app.scale) as i32,
        y: origin.y + (HEIGHT * 0.5 * app.scale) as i32,
    };
    app.open(input.clone(), point, false)?;
    let (_, scale) = screen(point);
    let petal = POINT {
        x: point.x + (32. * scale) as i32,
        y: point.y - (55. * scale) as i32,
    };
    let at = |x: f32, y: f32| POINT {
        x: point.x + (x * scale).round() as i32,
        y: point.y + (y * scale).round() as i32,
    };
    let check_seams = || -> Result<()> {
        for i in 0..6 {
            let a = (30. + 60. * i as f32).to_radians();
            for r in [32., 62., 90., 101.] {
                let p = at(r * a.cos(), r * a.sin());
                ensure!(
                    unsafe { WindowFromPoint(p) } == popup,
                    "Mouse passed through seam {i} at {r}"
                );
            }
        }
        ensure!(
            unsafe { WindowFromPoint(at(125., 100.)) } != popup,
            "Popup intercepted an outside pixel"
        );
        Ok(())
    };
    check_seams()?;
    let menu = app.overlay.as_mut().unwrap();
    std::thread::sleep(Duration::from_millis(190));
    ensure!(menu.tick(petal)?);
    check_seams()?;
    std::thread::sleep(Duration::from_millis(360));
    ensure!(menu.tick(petal)?);
    ensure!(
        unsafe { WindowFromPoint(at(0., -106.)) } == popup,
        "Options gap"
    );
    check_seams()?;
    menu.select(at(0., -65.))?;
    ensure!(!menu.busy() && !input.with_extension("jpg").exists());
    app.close_menu();
    app.open(input.clone(), point, false)?;
    check_seams()?;
    let menu = app.overlay.as_mut().unwrap();
    ensure!(menu.tick(petal)? && menu.select(petal)? && menu.busy());
    ensure!(
        unsafe { WindowFromPoint(point) } != popup,
        "Conversion still intercepts input"
    );
    let start = Instant::now();
    while menu.busy() && start.elapsed() < Duration::from_secs(8) {
        std::thread::sleep(Duration::from_millis(20));
        menu.tick(petal)?;
    }
    ensure!(!menu.busy() && input.exists() && input.with_extension("jpg").metadata()?.len() > 0);
    ensure!(
        unsafe { WindowFromPoint(point) } != popup,
        "Completed check mark intercepts input"
    );
    app.close_menu();
    app.open(input, point, false)?;
    check_seams()?;
    app.close_menu();
    drop(app);
    unsafe {
        DestroyWindow(popup)?;
        DestroyWindow(hwnd)?;
    }
    Ok(())
}

// Optional interactive benchmark. Count completed layered window submissions,
// not just timer notifications, and keep measurements out of production builds.
fn measure_frames(app: &mut App, path: &std::path::Path) -> Result<()> {
    use crate::canvas::FRAME_TIMES;
    let mut mode = DEVMODEW {
        dmSize: size_of::<DEVMODEW>() as u16,
        ..Default::default()
    };
    unsafe {
        let _ = EnumDisplaySettingsW(None, ENUM_CURRENT_SETTINGS, &mut mode);
    }
    eprintln!(
        "Primary {} Hz, animations={}",
        mode.dmDisplayFrequency,
        crate::motion::windows_enabled()
    );
    if !crate::motion::windows_enabled() {
        return Ok(());
    }
    for _ in 0..3 {
        for phase in ["open", "minimize", "restore", "hide", "wheel"] {
            // Simulate the idle interval between user actions. No deadline
            // from a previous transition should affect the first frame.
            let mut clock = FrameClock::new();
            FRAME_TIMES.with(|v| v.borrow_mut().clear());
            let start = Instant::now();
            match phase {
                "open" | "restore" => app.show()?,
                "minimize" => app.hide(Destination::Taskbar)?,
                "hide" => app.hide(Destination::Tray)?,
                _ => app.open(path.to_path_buf(), cursor(), false)?,
            }
            let setup = start.elapsed();
            let mut rendering = vec![];
            while app.slide.is_some() || app.overlay.as_ref().is_some_and(Overlay::animating) {
                ensure!(
                    start.elapsed() < Duration::from_secs(2),
                    "animation timeout"
                );
                let Some(msg) = app.next_message(&mut clock)? else {
                    anyhow::bail!("Benchmark interrupted");
                };
                let rendering_start = Instant::now();
                app.event(&msg)?;
                if msg.message == FRAME {
                    rendering.push(rendering_start.elapsed().as_secs_f64() * 1000.);
                }
            }
            let times = FRAME_TIMES.with(|v| v.take());
            // The first submission precedes ShowWindow. Account for the time
            // spent showing the window separately from the visible animation.
            let first = times
                .first()
                .map_or(0., |t| (*t - start).as_secs_f64() * 1000.);
            let mut intervals: Vec<_> = times
                .windows(2)
                .map(|p| (p[1] - p[0]).as_secs_f64() * 1000.)
                .collect();
            let first_gap = intervals.first().copied().unwrap_or_default();
            let max_after_first = intervals.iter().skip(1).copied().fold(0., f64::max);
            intervals.sort_by(f64::total_cmp);
            rendering.sort_by(f64::total_cmp);
            let median = |v: &[f64]| v.get(v.len() / 2).copied().unwrap_or_default();
            eprintln!(
                "{phase} {:.2}x: {} frames, first {first:.1}ms, setup {:.1}ms, first gap {first_gap:.2}ms, median gap {:.2}ms, subsequent max {max_after_first:.2}ms, median render {:.2}ms",
                app.scale, times.len(), setup.as_secs_f64() * 1000., median(&intervals), median(&rendering)
            );
            app.close_menu();
        }
    }
    Ok(())
}

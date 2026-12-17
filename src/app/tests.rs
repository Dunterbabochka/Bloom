use super::*;
use std::fs;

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
        hwnd,
        popup,
        tray: Tray::new(hwnd, icon)?,
        settings: Settings::new(Prefs::default()),
        scale: 1.,
        placed: false,
        minimized: false,
        slide: None,
        demo_start: None,
        dragging: false,
        key_id: 0,
        probe: None,
        overlay: None,
    };
    let end = || Instant::now() + Duration::from_secs(1);
    app.show()?;
    app.slide_tick(Instant::now() + Duration::from_millis(85))?;
    app.slide_tick(end())?;
    ensure!(app.slide.is_none() && unsafe { IsWindowVisible(hwnd).as_bool() });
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
    app.hide(Destination::Tray)?;
    app.slide_tick(end())?;
    ensure!(!unsafe { IsWindowVisible(hwnd).as_bool() });
    let origin = app.position();
    let point = POINT {
        x: origin.x + (478. * app.scale) as i32,
        y: origin.y + (353. * app.scale) as i32,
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

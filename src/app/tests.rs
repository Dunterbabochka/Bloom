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
        dragging: false,
        key_id: 0,
        probe: None,
        overlay: None,
    };
    app.draw()?;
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
    let menu = app.overlay.as_mut().unwrap();
    ensure!(menu.tick(petal)? && menu.select(petal)? && menu.busy());
    let start = Instant::now();
    while menu.busy() && start.elapsed() < Duration::from_secs(8) {
        std::thread::sleep(Duration::from_millis(20));
        menu.tick(petal)?;
    }
    ensure!(!menu.busy() && input.exists() && input.with_extension("jpg").metadata()?.len() > 0);
    app.close_menu();
    drop(app);
    unsafe {
        DestroyWindow(popup)?;
        DestroyWindow(hwnd)?;
    }
    Ok(())
}

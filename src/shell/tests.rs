use super::*;
use std::time::{Duration, Instant};

unsafe fn check_item(ui: &IUIAutomation, browser: &IWebBrowser2, file: &Path) -> Result<bool> {
    let hwnd = HWND(browser.HWND()?.0 as *mut _);
    let root = ui.ElementFromHandle(hwnd)?;
    for name in ["BloomHoverProbe.png", "BloomHoverProbe"] {
        let condition = ui.CreatePropertyCondition(UIA_NamePropertyId, &VARIANT::from(name))?;
        let Ok(element) = root.FindFirst(TreeScope_Descendants, &condition) else {
            continue;
        };
        let b = element.CurrentBoundingRectangle()?;
        let p = POINT {
            x: (b.left + b.right) / 2,
            y: (b.top + b.bottom) / 2,
        };
        let walker = ui.RawViewWalker()?;
        let mut ancestor = element.clone();
        let mut view = HWND::default();
        for _ in 0..15 {
            if let Ok(mut handle) = ancestor.CurrentNativeWindowHandle() {
                while !handle.is_invalid() && handle != hwnd {
                    if class(handle) == "SHELLDLL_DefView" {
                        view = handle;
                        break;
                    }
                    handle = GetAncestor(handle, GA_PARENT);
                }
            }
            if !view.is_invalid() {
                break;
            }
            let Ok(parent) = walker.GetParentElement(&ancestor) else {
                break;
            };
            ancestor = parent;
        }
        ensure!(
            !view.is_invalid(),
            "Нет SHELLDLL_DefView в дереве UI Automation"
        );
        let folder =
            folder_for_view(view).ok_or_else(|| anyhow::anyhow!("Папка вкладки не определена"))?;
        let found = resolve(&folder, name, true)?;
        ensure!(
            found
                .as_ref()
                .is_some_and(|s| s.canonicalize().ok() == file.canonicalize().ok()),
            "Неверный файл вкладки"
        );
        let visible = GetAncestor(WindowFromPoint(p), GA_ROOT) == GetAncestor(hwnd, GA_ROOT);
        let actual = std::thread::spawn(move || hovered(p)).join().unwrap();
        if visible {
            ensure!(actual == found, "Файл под курсором не определён");
            eprintln!("Verified visible Explorer item");
        } else {
            ensure!(actual != found, "Выбран файл за другим окном");
            eprintln!("Verified Explorer item, tab and occlusion guard. Direct hover requires an unobstructed desktop.");
        }
        return Ok(true);
    }
    Ok(false)
}

// Do not move the cursor, force foreground, or change the selection.
#[test]
#[ignore = "Opens a temporary Explorer folder"]
fn explorer_hover() -> Result<()> {
    let _apt = crate::Apartment::sta()?;
    let dir = tempfile::Builder::new().prefix("BloomHover-").tempdir()?;
    let file = dir.path().join("BloomHoverProbe.png");
    std::fs::copy("docs/design/settings-light.png", &file)?;
    let token = dir.path().file_name().unwrap().to_string_lossy();
    let mut child = std::process::Command::new("explorer.exe")
        .arg(dir.path())
        .spawn()?;
    let start = Instant::now();
    unsafe {
        let windows: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL)?;
        let ui: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
        loop {
            std::thread::sleep(Duration::from_millis(300));
            let timeout = start.elapsed() > Duration::from_secs(10);
            for i in 0..windows.Count()? {
                let Ok(dispatch) = windows.Item(&VARIANT::from(i)) else {
                    continue;
                };
                let Ok(browser) = dispatch.cast::<IWebBrowser2>() else {
                    continue;
                };
                let fixture = || {
                    browser
                        .LocationURL()
                        .is_ok_and(|s| s.to_string().ends_with(token.as_ref()))
                };
                if !fixture() {
                    continue;
                }
                let checked = check_item(&ui, &browser, &file);
                if matches!(checked, Ok(false)) && !timeout {
                    continue;
                }
                if fixture() {
                    let _ = browser.Quit();
                }
                let _ = child.try_wait();
                ensure!(checked?, "Не найден тестовый файл");
                return Ok(());
            }
            ensure!(!timeout, "Не найдена тестовая папка");
        }
    }
}

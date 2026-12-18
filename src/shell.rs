use crate::prefs::dword;
use anyhow::{ensure, Result};
use std::{
    ffi::OsString,
    os::windows::ffi::OsStringExt,
    path::{Path, PathBuf},
};
use windows::{
    core::{w, Interface, PWSTR},
    Win32::{
        Foundation::*,
        System::{Com::*, Variant::VARIANT},
        UI::{Accessibility::*, Shell::*, WindowsAndMessaging::*},
    },
};

unsafe fn take_path(s: PWSTR) -> PathBuf {
    let path = PathBuf::from(OsString::from_wide(s.as_wide()));
    CoTaskMemFree(Some(s.0.cast()));
    path
}
pub fn pick(owner: HWND) -> Result<Option<PathBuf>> {
    unsafe {
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        dialog.SetTitle(w!("Bloom — выберите файл"))?;
        dialog.SetFileTypes(&[Common::COMDLG_FILTERSPEC {
            pszName: w!("Изображения, аудио и видео"),
            pszSpec: w!("*.png;*.jpg;*.jpeg;*.bmp;*.tiff;*.tif;*.gif;*.ico;*.jxr;*.mp3;*.wav;*.flac;*.m4a;*.aac;*.ogg;*.opus;*.mp4;*.mkv;*.mov;*.webm;*.avi;*.wmv"),
        }])?;
        if let Err(e) = dialog.Show(Some(owner)) {
            if e.code() == ERROR_CANCELLED.to_hresult() {
                return Ok(None);
            }
            return Err(e.into());
        }
        Ok(Some(take_path(
            dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?,
        )))
    }
}

fn class(hwnd: HWND) -> String {
    let mut name = [0u16; 128];
    let len = unsafe { GetClassNameW(hwnd, &mut name) };
    String::from_utf16_lossy(&name[..len as usize])
}

unsafe fn item_name(point: POINT) -> Option<String> {
    let ui: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()?;
    let mut item = ui.ElementFromPoint(point).ok()?;
    let walker = ui.RawViewWalker().ok()?;
    for _ in 0..7 {
        let kind = item.CurrentControlType().ok()?;
        if [UIA_ListItemControlTypeId, UIA_DataItemControlTypeId].contains(&kind) {
            let r = item.CurrentBoundingRectangle().ok()?;
            return ((r.left..r.right).contains(&point.x) && (r.top..r.bottom).contains(&point.y))
                .then(|| item.CurrentName().ok().map(|s| s.to_string()))
                .flatten();
        }
        if [
            UIA_ListControlTypeId,
            UIA_TreeItemControlTypeId,
            UIA_WindowControlTypeId,
        ]
        .contains(&kind)
        {
            return None;
        }
        item = walker.GetParentElement(&item).ok()?;
    }
    None
}

// Compare the actual folder view, since Explorer tabs can share a top-level window.
unsafe fn folder_for_view(view: HWND) -> Option<PathBuf> {
    let windows: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL).ok()?;
    for i in 0..windows.Count().ok()? {
        let Ok(dispatch) = windows.Item(&VARIANT::from(i)) else {
            continue;
        };
        let Ok(provider) = dispatch.cast::<IServiceProvider>() else {
            continue;
        };
        let Ok(browser) = provider.QueryService::<IShellBrowser>(&SID_STopLevelBrowser) else {
            continue;
        };
        let Ok(active) = browser.QueryActiveShellView() else {
            continue;
        };
        if active.GetWindow().ok() != Some(view) {
            continue;
        }
        let folder: IPersistFolder2 = active.cast::<IFolderView>().ok()?.GetFolder().ok()?;
        let pidl = folder.GetCurFolder().ok()?;
        let item = SHCreateItemFromIDList::<IShellItem>(pidl);
        CoTaskMemFree(Some(pidl.cast()));
        return Some(take_path(
            item.ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?,
        ));
    }
    None
}

fn resolve(folder: &Path, name: &str, hidden: bool) -> Result<Option<PathBuf>> {
    ensure!(
        folder.is_absolute()
            && !name.trim().is_empty()
            && !matches!(name, "." | "..")
            && !name.contains(['\\', '/', ':', '*', '?', '<', '>', '"', '|', '\0']),
        "Недопустимое имя файла"
    );
    let path = folder.join(name);
    if path.is_dir() {
        return Ok(None);
    }
    let mut found = path.is_file().then_some(path);
    if hidden && folder.is_dir() {
        let lower = name.to_lowercase();
        for entry in folder.read_dir()? {
            let path = entry?.path();
            if path.extension().is_some()
                && path
                    .file_stem()
                    .is_some_and(|s| s.to_string_lossy().to_lowercase() == lower)
                && path.is_file()
            {
                ensure!(found.is_none(), "Включите показ расширений в Проводнике.");
                found = Some(path);
            }
        }
    }
    Ok(found)
}

pub fn hovered(point: POINT) -> Option<PathBuf> {
    let _apt = crate::Apartment::sta().ok()?;
    unsafe {
        let hit = WindowFromPoint(point);
        let root = GetAncestor(hit, GA_ROOT);
        let desktop = match class(root).as_str() {
            "Progman" | "WorkerW" => true,
            "CabinetWClass" | "ExploreWClass" => false,
            _ => return None,
        };
        let mut view = hit;
        while view != root && !view.is_invalid() && class(view) != "SHELLDLL_DefView" {
            view = GetAncestor(view, GA_PARENT);
        }
        if view == root || view.is_invalid() {
            return None;
        }
        let name = item_name(point)?;
        let hidden = dword(
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Advanced"),
            w!("HideFileExt"),
        ) != Some(0);
        let file = if desktop {
            let find = |id| {
                resolve(
                    &take_path(SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None)?),
                    &name,
                    hidden,
                )
            };
            let user = find(&FOLDERID_Desktop).ok()?;
            let public = find(&FOLDERID_PublicDesktop).ok()?;
            user.xor(public)?
        } else {
            resolve(&folder_for_view(view)?, &name, hidden).ok()??
        };
        (WindowFromPoint(point) == hit && (hit == view || IsChild(view, hit).as_bool()))
            .then_some(file)
    }
}

#[cfg(test)]
mod tests;

#[test]
fn hidden_extensions() -> Result<()> {
    let d = tempfile::tempdir()?;
    let a = d.path().join("Мой кадр.2.jpg");
    std::fs::write(&a, b"a")?;
    assert_eq!(resolve(d.path(), "Мой кадр.2", true)?, Some(a.clone()));
    std::fs::write(a.with_extension("png"), b"b")?;
    assert!(resolve(d.path(), "Мой кадр.2", true).is_err());
    assert_eq!(resolve(d.path(), "Мой кадр.2.jpg", false)?, Some(a));
    assert!(resolve(d.path(), "../other.jpg", true).is_err());
    Ok(())
}

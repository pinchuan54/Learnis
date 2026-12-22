//! 在鼠标处弹出系统菜单。菜单要有一个窗口当主人，临时建一个看不见的，所以哪个线程都能用。

use windows::Win32::Foundation::POINT;
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DestroyMenu, DestroyWindow, GetCursorPos,
    GetForegroundWindow, HMENU, MF_CHECKED, MF_POPUP, MF_SEPARATOR, MF_STRING, SetForegroundWindow,
    TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenuEx, WS_EX_TOOLWINDOW, WS_POPUP,
};
use windows::core::{HSTRING, Result, w};

use crate::platform::MenuItem;

/// 选完或关掉才返回；没选时是空
pub fn popup_menu(items: &[MenuItem]) -> Option<String> {
    let mut ids = Vec::new();
    // SAFETY：窗口和菜单都是刚建的，用完就删；子菜单跟着菜单一起删
    let picked = unsafe {
        let menu = CreatePopupMenu().ok()?;
        let shown = fill(menu, items, &mut ids).and_then(|()| show(menu));
        let _ = DestroyMenu(menu);
        shown.ok()?
    };
    // 编号从 1 开始，0 是没选
    ids.into_iter().nth(picked.checked_sub(1)?)
}

unsafe fn fill(menu: HMENU, items: &[MenuItem], ids: &mut Vec<String>) -> Result<()> {
    for item in items {
        let text = HSTRING::from(&item.text);
        // SAFETY：文字在调用期间有效
        unsafe {
            if item.text.is_empty() {
                AppendMenuW(menu, MF_SEPARATOR, 0, None)?;
            } else if !item.items.is_empty() {
                let inside = CreatePopupMenu()?;
                fill(inside, &item.items, ids)?;
                AppendMenuW(menu, MF_POPUP, inside.0 as usize, &text)?;
            } else {
                ids.push(item.id.clone());
                let checked = if item.checked == Some(true) {
                    MF_CHECKED
                } else {
                    MF_STRING
                };
                AppendMenuW(menu, checked, ids.len(), &text)?;
            }
        }
    }
    Ok(())
}

unsafe fn show(menu: HMENU) -> Result<usize> {
    let mut at = POINT::default();
    // SAFETY：窗口只在这里用。它要在最前面，点菜单外面时菜单才会关；关掉后把焦点还回去
    unsafe {
        GetCursorPos(&mut at)?;
        let owner = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            w!("STATIC"),
            None,
            WS_POPUP,
            at.x,
            at.y,
            0,
            0,
            None,
            None,
            None,
            None,
        )?;
        let before = GetForegroundWindow();
        let _ = SetForegroundWindow(owner);
        let flags = TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON;
        let picked = TrackPopupMenuEx(menu, flags.0, at.x, at.y, owner, None);
        let _ = SetForegroundWindow(before);
        let _ = DestroyWindow(owner);
        Ok(picked.0 as usize)
    }
}

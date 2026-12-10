//! 主窗口的系统材质（#73）：Mica 取桌面壁纸的颜色，Acrylic 模糊窗口后面的内容。
//!
//! 主窗口在配置里是透明的，材质由系统画在网页下面。窗口失去焦点、系统关掉「透明效果」时，
//! 系统自己换成实色。Windows 11 22H2 以前和其他平台开不了，页面就用实色底（见 `useWindowMaterial`）。

use tauri::{AppHandle, Manager, Runtime};

use crate::db::Db;
use crate::domain::settings::{self, WindowMaterial};

/// 按设置给主窗口开材质，返回是否开成了（主窗口不在、读不到设置、系统不支持都是 false）
pub fn sync<R: Runtime>(app: &AppHandle<R>) -> bool {
    let Some(window) = app.get_webview_window("main") else {
        return false;
    };
    let material = app
        .try_state::<Db>()
        .and_then(|db| db.with(|conn| settings::get(conn)).ok())
        .map(|settings| settings.window_material)
        .unwrap_or_default();
    apply(&window, material)
}

#[cfg(target_os = "windows")]
fn apply<R: Runtime>(window: &tauri::WebviewWindow<R>, material: WindowMaterial) -> bool {
    use windows::Win32::Graphics::Dwm::{
        DWM_SYSTEMBACKDROP_TYPE, DWMSBT_MAINWINDOW, DWMSBT_TRANSIENTWINDOW,
        DWMWA_SYSTEMBACKDROP_TYPE, DwmSetWindowAttribute,
    };

    let Ok(hwnd) = window.hwnd() else {
        return false;
    };
    let kind = match material {
        WindowMaterial::Mica => DWMSBT_MAINWINDOW,
        WindowMaterial::Acrylic => DWMSBT_TRANSIENTWINDOW,
    };
    // SAFETY：只设置窗口属性；参数指向局部变量、大小正确。不支持的系统（22H2 以前）返回错误
    unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_SYSTEMBACKDROP_TYPE,
            (&raw const kind).cast(),
            size_of::<DWM_SYSTEMBACKDROP_TYPE>() as u32,
        )
    }
    .is_ok()
}

#[cfg(not(target_os = "windows"))]
fn apply<R: Runtime>(_window: &tauri::WebviewWindow<R>, _material: WindowMaterial) -> bool {
    false
}

//! 主窗口的系统材质（#73）：Mica 取桌面壁纸的颜色，Acrylic 模糊窗口后面的内容；
//! 「无」（#78）不用系统材质，透明窗口直接透出桌面。
//!
//! 主窗口在配置里是透明的，材质由系统画在网页下面。窗口失去焦点、系统关掉「透明效果」时，
//! 系统自己换成实色；「无」不受这些影响。Windows 11 22H2 以前开不了 Mica / Acrylic，
//! 其他平台都开不了，页面就用实色底（见 `useWindowMaterial`）。

use tauri::{AppHandle, Manager, Runtime};

use crate::db::Db;
use crate::domain::settings::{self, WindowMaterial};

/// 按设置给主窗口开材质，返回窗口能不能透（主窗口不在、读不到设置、系统不支持都是 false）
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
        DWM_SYSTEMBACKDROP_TYPE, DWMSBT_MAINWINDOW, DWMSBT_NONE, DWMSBT_TRANSIENTWINDOW,
        DWMWA_SYSTEMBACKDROP_TYPE, DwmExtendFrameIntoClientArea, DwmSetWindowAttribute,
    };
    use windows::Win32::UI::Controls::MARGINS;

    let Ok(hwnd) = window.hwnd() else {
        return false;
    };
    let kind = match material {
        WindowMaterial::Mica => DWMSBT_MAINWINDOW,
        WindowMaterial::Acrylic => DWMSBT_TRANSIENTWINDOW,
        WindowMaterial::None => DWMSBT_NONE,
    };
    // 系统材质只画在窗口边框里，把边框延伸到整个窗口，内容区才有材质；
    // 不延伸的话内容区只有一块不随背后变化的实色（#78）
    let margins = MARGINS {
        cxLeftWidth: -1,
        cxRightWidth: -1,
        cyTopHeight: -1,
        cyBottomHeight: -1,
    };
    // SAFETY：只设置窗口属性；参数指向局部变量、大小正确。不支持的系统（22H2 以前）返回错误
    let set = unsafe {
        DwmExtendFrameIntoClientArea(hwnd, &margins).is_ok()
            && DwmSetWindowAttribute(
                hwnd,
                DWMWA_SYSTEMBACKDROP_TYPE,
                (&raw const kind).cast(),
                size_of::<DWM_SYSTEMBACKDROP_TYPE>() as u32,
            )
            .is_ok()
    };
    // 「无」只是关掉材质，窗口本身就是透明的，旧系统设不上也照样透
    set || material == WindowMaterial::None
}

#[cfg(not(target_os = "windows"))]
fn apply<R: Runtime>(_window: &tauri::WebviewWindow<R>, _material: WindowMaterial) -> bool {
    false
}

//! 窗口的系统材质（#73）：由系统画在透明的网页下面。Windows 11 22H2 以前没有。

use tauri::{Runtime, WebviewWindow};
use windows::Win32::Graphics::Dwm::{
    DWM_SYSTEMBACKDROP_TYPE, DWMSBT_MAINWINDOW, DWMSBT_NONE, DWMSBT_TRANSIENTWINDOW,
    DWMWA_SYSTEMBACKDROP_TYPE, DwmExtendFrameIntoClientArea, DwmSetWindowAttribute,
};
use windows::Win32::UI::Controls::MARGINS;

use crate::domain::settings::WindowMaterial;

/// 给窗口开系统材质，返回窗口能不能透
pub fn apply_material<R: Runtime>(window: &WebviewWindow<R>, material: WindowMaterial) -> bool {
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

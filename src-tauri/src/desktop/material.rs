//! 主窗口的系统材质（#73）：Mica 取桌面壁纸的颜色，Acrylic 模糊窗口后面的内容；
//! 「无」（#78）不用系统材质，透明窗口直接透出桌面。
//!
//! 主窗口在配置里是透明的，材质由系统画在网页下面。窗口失去焦点、系统关掉「透明效果」时，
//! 系统自己换成实色；「无」不受这些影响。Windows 11 22H2 以前开不了 Mica / Acrylic，
//! 其他平台都开不了，页面就用实色底（见 `useWindowMaterial`）。

use tauri::{AppHandle, Manager, Runtime};

use crate::db::Db;
use crate::domain::settings;
use crate::platform;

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
    platform::apply_material(&window, material)
}

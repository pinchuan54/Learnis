//! Windows 以外的平台：能用窗口库做到的照做，做不到的给出替代。

use tauri::{AppHandle, PhysicalPosition, PhysicalSize, Runtime, WebviewWindow};

use super::{CursorAt, Reply};
use crate::domain::settings::WindowMaterial;

/// 读不到最后一次键鼠操作的时间，离开检测不工作
pub fn last_input_at(_now_ms: i64) -> Option<i64> {
    None
}

pub fn locked() -> bool {
    false
}

/// 没有系统材质，页面用实色底
pub fn apply_material<R: Runtime>(_window: &WebviewWindow<R>, _material: WindowMaterial) -> bool {
    false
}

/// 发不了带按钮的通知，返回 `false`，由调用的地方换成普通通知
pub fn notify_with_actions<R: Runtime>(
    _app: &AppHandle<R>,
    _title: &str,
    _body: &str,
    _actions: &[(&str, &str)],
    _reply: impl Fn(Reply) + Send + 'static,
) -> bool {
    false
}

/// 主窗口关掉前在哪、多大，是不是最大化
#[derive(Debug, Clone, Copy)]
pub struct Place {
    at: PhysicalPosition<i32>,
    size: PhysicalSize<u32>,
    maximized: bool,
}

pub fn place_of<R: Runtime>(window: &WebviewWindow<R>) -> Option<Place> {
    Some(Place {
        at: window.outer_position().ok()?,
        size: window.inner_size().ok()?,
        maximized: window.is_maximized().ok()?,
    })
}

pub fn put_back<R: Runtime>(window: &WebviewWindow<R>, place: Place) {
    let _ = window.set_size(place.size);
    let _ = window.set_position(place.at);
    if place.maximized {
        let _ = window.maximize();
    }
}

pub fn place_window<R: Runtime>(
    window: &WebviewWindow<R>,
    (x, y): (i32, i32),
    (width, height): (i32, i32),
) {
    let _ = window.set_size(PhysicalSize::new(width, height));
    let _ = window.set_position(PhysicalPosition::new(x, y));
}

/// 悬浮窗的窗口，给看鼠标的后台线程用
pub struct FloatHandle<R: Runtime>(WebviewWindow<R>);

pub fn float_handle<R: Runtime>(window: &WebviewWindow<R>) -> Option<FloatHandle<R>> {
    Some(FloatHandle(window.clone()))
}

impl<R: Runtime> FloatHandle<R> {
    /// 建窗口时设的置顶就够了
    pub fn keep_topmost(&self) {}

    pub fn cursor(&self) -> Option<CursorAt> {
        let cursor = self.0.cursor_position().ok()?;
        let origin = self.0.inner_position().ok()?;
        let size = self.0.inner_size().ok()?;
        let at = (
            cursor.x - f64::from(origin.x),
            cursor.y - f64::from(origin.y),
        );
        let inside = (0.0..f64::from(size.width)).contains(&at.0)
            && (0.0..f64::from(size.height)).contains(&at.1);
        Some((at, inside))
    }
}

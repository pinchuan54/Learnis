//! 悬浮窗的窗口句柄。后台线程拿着它直接调系统接口：每次都通过窗口库取的话要往返一次主线程，
//! 点击穿透期间每秒要看六十多次鼠标。

use tauri::{Runtime, WebviewWindow};
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::UI::WindowsAndMessaging::{GetCursorPos, GetWindowRect};

use super::topmost;
use crate::platform::CursorAt;

pub struct FloatHandle(HWND);

pub fn float_handle<R: Runtime>(window: &WebviewWindow<R>) -> Option<FloatHandle> {
    window.hwnd().ok().map(FloatHandle)
}

impl FloatHandle {
    /// 被别的窗口盖住就放回最上层
    pub fn keep_topmost(&self) {
        topmost::keep(self.0);
    }

    pub fn cursor(&self) -> Option<CursorAt> {
        let mut cursor = POINT::default();
        let mut rect = RECT::default();
        // SAFETY：只读取当前鼠标和窗口矩形，指针指向本函数栈上的局部变量
        unsafe {
            GetCursorPos(&mut cursor).ok()?;
            GetWindowRect(self.0, &mut rect).ok()?;
        }
        let width = f64::from((rect.right - rect.left).max(0));
        let height = f64::from((rect.bottom - rect.top).max(0));
        let at = (
            f64::from(cursor.x - rect.left),
            f64::from(cursor.y - rect.top),
        );
        let inside = (0.0..width).contains(&at.0) && (0.0..height).contains(&at.1);
        Some((at, inside))
    }
}

//! 现在有哪几块屏幕。

use tauri::{AppHandle, Runtime};
use windows::Win32::Foundation::{LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::USER_DEFAULT_SCREEN_DPI;
use windows::core::BOOL;

use crate::platform::Display;

/// 直接问系统，不经过窗口库：窗口库要等主线程，主线程正在建主窗口的话要等约 0.25 秒，
/// 这时按下悬浮窗就不跟手（#131）
pub fn displays<R: Runtime>(_app: &AppHandle<R>) -> Vec<Display> {
    let mut found: Vec<HMONITOR> = Vec::new();
    let list = LPARAM(&raw mut found as isize);
    // SAFETY：调用返回之前回调就全部跑完了，`found` 一直都在
    let _ = unsafe { EnumDisplayMonitors(None, None, Some(add), list) };
    found.into_iter().filter_map(display).collect()
}

unsafe extern "system" fn add(monitor: HMONITOR, _: HDC, _: *mut RECT, list: LPARAM) -> BOOL {
    // SAFETY：`list` 是 `displays` 传进来的，指向它栈上的列表，只有这里在用
    unsafe { &mut *(list.0 as *mut Vec<HMONITOR>) }.push(monitor);
    true.into()
}

/// 刚好拔掉的读不出来，当作没有
fn display(monitor: HMONITOR) -> Option<Display> {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY：指针指向本函数栈上的局部变量，大小已经填好
    unsafe { GetMonitorInfoW(monitor, &mut info) }.ok().ok()?;
    let (mut dpi, mut same) = (USER_DEFAULT_SCREEN_DPI, 0);
    // SAFETY：同上。读不出来时留着默认的 100%
    let _ = unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut same) };
    let area = info.rcWork;
    Some(Display {
        at: (area.left, area.top),
        size: (area.right - area.left, area.bottom - area.top),
        scale: f64::from(dpi) / f64::from(USER_DEFAULT_SCREEN_DPI),
    })
}

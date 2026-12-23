//! 记下主窗口在哪、多大，再打开时放回去。

use tauri::{Runtime, WebviewWindow};
use windows::Win32::Foundation::{POINT, RECT};
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowPlacement, SW_HIDE, SW_SHOWMAXIMIZED, SW_SHOWMINIMIZED, SW_SHOWNORMAL,
    SetWindowPlacement, WINDOWPLACEMENT, WPF_RESTORETOMAXIMIZED,
};

/// 没最大化时在哪、多大，以及现在是不是最大化（最小化着的话，还原后是不是）
#[derive(Debug, Clone, Copy)]
pub struct Place {
    normal: RECT,
    maximized: bool,
}

pub fn place_of<R: Runtime>(window: &WebviewWindow<R>) -> Option<Place> {
    let mut placement = placement();
    // SAFETY：只读取还在的窗口，指针指向本函数栈上的局部变量
    unsafe { GetWindowPlacement(window.hwnd().ok()?, &mut placement) }.ok()?;
    let show = placement.showCmd;
    // 贴靠成半屏时，系统记的是贴靠之前的位置，要用现在的
    let now = (show == SW_SHOWNORMAL.0 as u32).then(|| here(window));
    Some(Place {
        normal: now.flatten().unwrap_or(placement.rcNormalPosition),
        maximized: show == SW_SHOWMAXIMIZED.0 as u32
            || show == SW_SHOWMINIMIZED.0 as u32
                && placement.flags.contains(WPF_RESTORETOMAXIMIZED),
    })
}

/// 窗口现在的位置，换算成 `WINDOWPLACEMENT` 用的坐标：从那块屏幕除掉任务栏以后的左上角算起
fn here<R: Runtime>(window: &WebviewWindow<R>) -> Option<RECT> {
    let (at, size) = (window.outer_position().ok()?, window.outer_size().ok()?);
    let screen = window.current_monitor().ok()??;
    let (whole, work) = (screen.position(), screen.work_area().position);
    let (left, top) = (at.x - (work.x - whole.x), at.y - (work.y - whole.y));
    Some(RECT {
        left,
        top,
        right: left + size.width as i32,
        bottom: top + size.height as i32,
    })
}

/// 窗口还藏着时放回原处。原来那块屏幕没了的话，系统自己会挪到看得见的地方
pub fn put_back<R: Runtime>(window: &WebviewWindow<R>, place: Place) {
    let Ok(hwnd) = window.hwnd() else { return };
    let placement = WINDOWPLACEMENT {
        showCmd: SW_HIDE.0 as u32,
        rcNormalPosition: place.normal,
        ..placement()
    };
    // 挪到显示缩放不同的屏幕时，窗口库会按新的缩放再改一次大小，所以放两次
    for _ in 0..2 {
        // SAFETY：句柄来自刚建好的窗口，指针指向本函数栈上的局部变量
        let _ = unsafe { SetWindowPlacement(hwnd, &placement) };
    }
    if place.maximized {
        // 窗口还藏着，只是记下来，显示时直接就是最大化的
        let _ = window.maximize();
    }
}

fn placement() -> WINDOWPLACEMENT {
    WINDOWPLACEMENT {
        length: size_of::<WINDOWPLACEMENT>() as u32,
        ptMinPosition: POINT { x: -1, y: -1 },
        ptMaxPosition: POINT { x: -1, y: -1 },
        ..Default::default()
    }
}

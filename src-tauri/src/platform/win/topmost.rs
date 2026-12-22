//! 让悬浮窗一直在最上层（#66）。
//!
//! 建窗口时的置顶只管那一刻：后打开的置顶窗口会盖住它，系统也会把它排到普通窗口下面
//! （置顶标记还在，tao 就以为不用再管）。所以隔一会儿看一眼，被盖住才重新放回最上层，不抢焦点。

use windows::Win32::Foundation::{HWND, LPARAM, RECT};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GW_OWNER, GetClassNameW, GetWindow, GetWindowRect, GetWindowThreadProcessId,
    HWND_TOPMOST, IsWindowVisible, SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOOWNERZORDER, SWP_NOSIZE, SetWindowPos,
};
use windows::core::BOOL;

/// 系统弹出菜单的窗口类名
const MENU_CLASS: &str = "#32768";

struct Search {
    target: HWND,
    rect: RECT,
    covered: bool,
}

/// 被别的窗口盖住就放回最上层；没被盖住什么都不做
pub fn keep(target: HWND) {
    let mut search = Search {
        target,
        rect: RECT::default(),
        covered: false,
    };
    // SAFETY：只读取窗口信息；`search` 在 EnumWindows 返回前一直有效，窗口已销毁时各接口只会返回错误
    unsafe {
        if GetWindowRect(target, &mut search.rect).is_err() {
            return;
        }
        // 回调提前停止时 EnumWindows 返回错误，不用管
        let _ = EnumWindows(Some(check), LPARAM(&raw mut search as isize));
        if search.covered {
            let _ = SetWindowPos(
                target,
                Some(HWND_TOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_ASYNCWINDOWPOS,
            );
        }
    }
}

/// 从上往下逐个看窗口，找到盖住悬浮窗的、或找到悬浮窗自己就停
unsafe extern "system" fn check(window: HWND, param: LPARAM) -> BOOL {
    // SAFETY：param 是 keep 传进来的 Search，枚举期间有效且只有这里在用
    let search = unsafe { &mut *(param.0 as *mut Search) };
    if window != search.target {
        // SAFETY：只读取窗口信息
        search.covered =
            unsafe { shown(window) && !own_menu(window) && !owned(window, search.target) }
                && overlaps(&search.rect, &unsafe { rect(window) });
    }
    (window != search.target && !search.covered).into()
}

/// 真的显示在屏幕上（不是隐藏的，也不是系统藏起来的）
unsafe fn shown(window: HWND) -> bool {
    let mut cloaked = 0u32;
    unsafe {
        IsWindowVisible(window).as_bool()
            && DwmGetWindowAttribute(
                window,
                DWMWA_CLOAKED,
                (&raw mut cloaked).cast(),
                size_of::<u32>() as u32,
            )
            .is_ok()
            && cloaked == 0
    }
}

/// Learnis 自己弹出的菜单（悬浮窗右键、托盘），要显示在悬浮窗上面
unsafe fn own_menu(window: HWND) -> bool {
    let mut class = [0u16; 16];
    let mut process = 0;
    unsafe {
        let len = GetClassNameW(window, &mut class) as usize;
        GetWindowThreadProcessId(window, Some(&mut process));
        String::from_utf16_lossy(&class[..len]) == MENU_CLASS && process == std::process::id()
    }
}

/// 悬浮窗自己的另一半（收鼠标的那个窗口），本来就在它上面
unsafe fn owned(window: HWND, by: HWND) -> bool {
    unsafe { GetWindow(window, GW_OWNER) }.is_ok_and(|owner| owner == by)
}

unsafe fn rect(window: HWND) -> RECT {
    let mut rect = RECT::default();
    let _ = unsafe { GetWindowRect(window, &mut rect) };
    rect
}

fn overlaps(a: &RECT, b: &RECT) -> bool {
    a.left.max(b.left) < a.right.min(b.right) && a.top.max(b.top) < a.bottom.min(b.bottom)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
        RECT {
            left,
            top,
            right,
            bottom,
        }
    }

    #[test]
    fn overlap_needs_shared_area() {
        let float = r(100, 100, 200, 160);
        assert!(overlaps(&float, &r(0, 0, 3840, 2160)));
        assert!(overlaps(&float, &r(199, 159, 300, 300)));
        assert!(overlaps(&float, &r(120, 120, 130, 130)));
        // 只挨着边、空的矩形不算
        assert!(!overlaps(&float, &r(200, 100, 300, 160)));
        assert!(!overlaps(&float, &r(0, 0, 100, 100)));
        assert!(!overlaps(&float, &r(0, 0, 0, 0)));
        assert!(!overlaps(&float, &r(150, 150, 150, 150)));
    }
}

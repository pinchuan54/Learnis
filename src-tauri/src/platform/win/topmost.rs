//! 让悬浮窗一直在最上层（#66）。
//!
//! 建窗口时的置顶只管那一刻：后打开的置顶窗口会盖住它，系统也会把它排到普通窗口下面
//! （置顶标记还在，tao 就以为不用再管）。所以隔一会儿看一眼，被盖住才重新放回最上层，不抢焦点。

use windows::Win32::Foundation::{HWND, LPARAM, RECT};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetClassNameW, GetWindowRect, GetWindowThreadProcessId, HWND_TOPMOST,
    IsWindowVisible, SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetWindowPos,
};
use windows::core::BOOL;

/// 系统弹出菜单的窗口类名
const MENU_CLASS: &str = "#32768";

/// 从上往下看到哪了
struct Search<'a> {
    ours: &'a [HWND],
    rect: RECT,
    order: Order,
}

struct Order {
    /// 自己的窗口还有几个没看到
    left: usize,
    /// 已经看到的窗口里有挡着的
    over: bool,
    covered: bool,
}

impl Order {
    fn new(ours: usize) -> Self {
        Self {
            left: ours,
            over: false,
            covered: false,
        }
    }

    /// 往下看一个窗口，返回还要不要接着看。挡着的窗口下面有自己的，才算被盖住
    fn see(&mut self, ours: bool, blocks: impl FnOnce() -> bool) -> bool {
        if ours {
            self.left -= 1;
            self.covered = self.over;
        } else {
            self.over = self.over || blocks();
        }
        self.left > 0 && !self.covered
    }
}

/// `ours` 是悬浮窗的全部窗口，叠在同一个位置，后面的都附属于第一个。
/// 有一个被别的窗口盖住就一起放回最上层；都没被盖住什么都不做
pub fn keep(ours: &[HWND]) {
    let Some(&main) = ours.first() else { return };
    let mut search = Search {
        ours,
        rect: RECT::default(),
        order: Order::new(ours.len()),
    };
    // SAFETY：只读取窗口信息；`search` 在 EnumWindows 返回前一直有效，窗口已销毁时各接口只会返回错误
    unsafe {
        if GetWindowRect(main, &mut search.rect).is_err() {
            return;
        }
        // 回调提前停止时 EnumWindows 返回错误，不用管
        let _ = EnumWindows(Some(check), LPARAM(&raw mut search as isize));
        if search.order.covered {
            // 不能加 SWP_NOOWNERZORDER：加了附属的窗口不会跟着上来
            let _ = SetWindowPos(
                main,
                Some(HWND_TOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS,
            );
        }
    }
}

/// 从上往下逐个看窗口，能下结论了就停
unsafe extern "system" fn check(window: HWND, param: LPARAM) -> BOOL {
    // SAFETY：param 是 keep 传进来的 Search，枚举期间有效且只有这里在用
    let search = unsafe { &mut *(param.0 as *mut Search) };
    let blocks = || {
        // SAFETY：只读取窗口信息
        unsafe { shown(window) && !own_menu(window) && overlaps(&search.rect, &rect(window)) }
    };
    search
        .order
        .see(search.ours.contains(&window), blocks)
        .into()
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
    use std::io::Write;

    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, GW_HWNDPREV, GetWindow, SW_SHOWNOACTIVATE,
        SWP_NOOWNERZORDER, ShowWindow, WINDOW_EX_STYLE, WS_EX_LAYERED, WS_EX_NOACTIVATE,
        WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
    };
    use windows::core::w;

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

    /// 从上到下的一串窗口：`Ours` 是悬浮窗的，`Over` 会挡住它，`Aside` 不会（没挨着、藏着、自己的菜单）
    #[derive(Clone, Copy, PartialEq)]
    enum Seen {
        Ours,
        Over,
        Aside,
    }
    use Seen::{Aside, Ours, Over};

    fn covered(ours: usize, stack: &[Seen]) -> bool {
        let mut order = Order::new(ours);
        let _ = stack
            .iter()
            .all(|&seen| order.see(seen == Ours, || seen == Over));
        order.covered
    }

    #[test]
    fn covered_when_anything_blocks_either_half() {
        assert!(covered(2, &[Over, Ours, Ours]));
        // 放画面的在最上面，管鼠标的被压在下面（#125）
        assert!(covered(2, &[Ours, Over, Ours]));
        assert!(!covered(2, &[Ours, Ours, Over]));
        assert!(!covered(2, &[Aside, Ours, Aside, Ours, Over]));
        assert!(covered(1, &[Aside, Over, Ours]));
        assert!(!covered(1, &[Ours, Over]));
    }

    /// 有一个窗口已经没了：下面的窗口不算盖住，不然每次都要抬
    #[test]
    fn missing_half_is_not_covered() {
        assert!(!covered(2, &[Ours, Over, Aside]));
        assert!(!covered(2, &[Over, Aside]));
        assert!(covered(2, &[Over, Ours]));
    }

    /// 真的窗口，放在屏幕外面，不抢焦点
    fn open(style: WINDOW_EX_STYLE, owner: Option<HWND>) -> Option<HWND> {
        let style = WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | style;
        // SAFETY：常规的建窗口、显示，用的是系统自带的窗口类
        unsafe {
            let window = CreateWindowExW(
                style,
                w!("STATIC"),
                None,
                WS_POPUP,
                -20000,
                -20000,
                120,
                40,
                owner,
                None,
                None,
                None,
            )
            .ok()?;
            let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
            shown(window).then_some(window)
        }
    }

    fn above(window: HWND, below: HWND) -> bool {
        // SAFETY：只读取窗口的先后
        let up = |at: &HWND| unsafe { GetWindow(*at, GW_HWNDPREV) }.ok();
        std::iter::successors(Some(below), up).any(|at| at == window)
    }

    #[test]
    fn both_halves_come_back_together() {
        let float = open(WS_EX_LAYERED | WS_EX_TRANSPARENT, None)
            .and_then(|glass| Some([glass, open(WINDOW_EX_STYLE(0), Some(glass))?]));
        let cover = open(WINDOW_EX_STYLE(0), None);
        let (Some([glass, touch]), Some(cover)) = (float, cover) else {
            // 没有桌面的环境建不出看得见的窗口。直接写标准错误，测试通过也看得到，在 GitHub 上是一条警告
            let _ = writeln!(
                std::io::stderr(),
                "::warning::没测到悬浮窗的真实层级：这里建不出看得见的窗口"
            );
            return;
        };
        let back = || above(glass, cover) && above(touch, cover);

        // 后打开的置顶窗口盖住了两个
        assert!(above(cover, touch) && above(touch, glass));
        keep(&[glass, touch]);
        assert!(back());

        // 已经分开的：遮挡夹在中间
        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER;
        // SAFETY：都是这里建的窗口
        unsafe {
            SetWindowPos(cover, Some(HWND_TOPMOST), 0, 0, 0, 0, flags).unwrap();
            SetWindowPos(glass, Some(HWND_TOPMOST), 0, 0, 0, 0, flags).unwrap();
        }
        assert!(above(glass, cover) && above(cover, touch));
        keep(&[glass, touch]);
        assert!(back());

        for window in [cover, touch, glass] {
            // SAFETY：都是这里建的窗口
            unsafe { DestroyWindow(window) }.unwrap();
        }
    }
}

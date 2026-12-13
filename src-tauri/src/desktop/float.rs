//! 悬浮窗：透明、置顶、不出现在任务栏、点它不抢走下面软件焦点的小窗口，显示计时、开始 / 暂停。
//!
//! - 用时才建、关掉就销毁，不用时不占内存；
//! - 可以和主窗口同时出现；点主窗口顶栏的按钮进入时收起主窗口；
//! - 计时中把主窗口关到托盘或最小化时，按设置自动出现；
//! - 开关时发 `float-open` 事件（true / false），主窗口顶栏的按钮据此高亮。
//!
//! 窗口的大小、位置和第一次显示都由悬浮窗页面自己处理（它知道内容多大、贴在哪条边），
//! 这里只负责建窗口、关窗口和点击穿透。
//!
//! 点击穿透（#64）：窗口比看得见的形状大一圈（投影、悬停放大、按钮展开的余量），鼠标在形状外面时
//! 页面打开穿透，点击直接落到下面的软件。穿透时页面收不到鼠标，由这里每隔一会儿看一眼鼠标，
//! 在窗口范围里就把位置发给页面，页面判断回到了形状上再关掉穿透。
//!
//! 最上层（#66）：同一个线程隔一会儿看一眼悬浮窗有没有被盖住，盖住了就放回最上层（`topmost.rs`）。

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread;
use std::time::Duration;

use tauri::{
    AppHandle, Emitter, Manager, Runtime, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
};

use super::tray;
use crate::db::Db;
use crate::domain::{sessions, settings};

pub const LABEL: &str = "float";
const OPEN_EVENT: &str = "float-open";
/// 穿透时鼠标在窗口范围里的位置（窗口里的物理像素）
const CURSOR_EVENT: &str = "float-cursor";
const CURSOR_POLL: Duration = Duration::from_millis(16);
/// 非穿透状态下检查窗口层级的间隔（约 0.1 秒）
const TOPMOST_POLL: Duration = Duration::from_millis(96);
/// 穿透状态下每看这么多次鼠标，检查一次有没有被盖住（约 0.1 秒）
#[cfg(target_os = "windows")]
const TOPMOST_EVERY: u32 = 6;

/// 穿透开着
static PASSTHROUGH: AtomicBool = AtomicBool::new(false);
/// 每建一次悬浮窗加一，旧窗口的看鼠标线程见到变了就停
static GENERATION: AtomicU64 = AtomicU64::new(0);

pub fn is_open<R: Runtime>(app: &AppHandle<R>) -> bool {
    app.get_webview_window(LABEL).is_some()
}

/// 打开悬浮窗（已经开着就不动）。窗口先隐藏，页面排好版、摆好位置后自己显示
pub fn open<R: Runtime>(app: &AppHandle<R>) {
    if is_open(app) {
        return;
    }
    let built = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("float.html".into()))
        .title("Learnis 悬浮窗")
        .inner_size(160.0, 64.0)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .focusable(false)
        .focused(false)
        .visible(false)
        .build();
    match built {
        Ok(window) => {
            watch(window);
            changed(app, true);
        }
        Err(err) => eprintln!("打开悬浮窗失败：{err}"),
    }
}

/// 页面按鼠标在不在形状上开关点击穿透
pub fn set_passthrough<R: Runtime>(app: &AppHandle<R>, on: bool) {
    if let Some(window) = app.get_webview_window(LABEL)
        && window.set_ignore_cursor_events(on).is_ok()
    {
        PASSTHROUGH.store(on, Ordering::Relaxed);
    }
}

/// 看着悬浮窗有没有被盖住；穿透时看着鼠标，进了窗口范围就把位置发给页面。窗口没了或换了新窗口就停
fn watch<R: Runtime>(window: WebviewWindow<R>) {
    let generation = GENERATION.fetch_add(1, Ordering::Relaxed) + 1;
    PASSTHROUGH.store(false, Ordering::Relaxed);
    thread::spawn(move || {
        let mut last = None;
        #[cfg(target_os = "windows")]
        let (hwnd, mut tick) = (window.hwnd().ok(), 0u32);
        while GENERATION.load(Ordering::Relaxed) == generation && is_open(window.app_handle()) {
            if !PASSTHROUGH.load(Ordering::Relaxed) {
                last = None;
                thread::sleep(TOPMOST_POLL);
                #[cfg(target_os = "windows")]
                if let Some(hwnd) = hwnd {
                    tick = 0;
                    super::topmost::keep(hwnd);
                }
                continue;
            }
            thread::sleep(CURSOR_POLL);
            #[cfg(target_os = "windows")]
            if let Some(hwnd) = hwnd {
                tick = (tick + 1) % TOPMOST_EVERY;
                if tick == 0 {
                    super::topmost::keep(hwnd);
                }
            }
            #[cfg(target_os = "windows")]
            let hit = hwnd.and_then(cursor_in_window_win);
            #[cfg(not(target_os = "windows"))]
            let hit = cursor_in_window(&window);
            let Some((at, inside)) = hit else {
                continue;
            };
            if inside && last != Some(at) {
                let _ = window.emit_to(LABEL, CURSOR_EVENT, at);
            }
            last = Some(at);
        }
    });
}

/// 读取鼠标相对悬浮窗左上角的物理坐标及是否落在窗口矩形内。
/// Windows 上直接在后台线程调 Win32 接口，避免穿透期间每秒近 200 次往返主线程。
#[cfg(target_os = "windows")]
fn cursor_in_window_win(hwnd: windows::Win32::Foundation::HWND) -> Option<((f64, f64), bool)> {
    use windows::Win32::Foundation::{POINT, RECT};
    use windows::Win32::UI::WindowsAndMessaging::{GetCursorPos, GetWindowRect};

    let mut cursor = POINT::default();
    let mut rect = RECT::default();
    // SAFETY：只读取当前鼠标和窗口矩形，指针指向本函数栈上的局部变量
    unsafe {
        GetCursorPos(&mut cursor).ok()?;
        GetWindowRect(hwnd, &mut rect).ok()?;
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

#[cfg(not(target_os = "windows"))]
fn cursor_in_window<R: Runtime>(window: &WebviewWindow<R>) -> Option<((f64, f64), bool)> {
    let cursor = window.cursor_position().ok()?;
    let origin = window.inner_position().ok()?;
    let size = window.inner_size().ok()?;
    let at = (
        cursor.x - f64::from(origin.x),
        cursor.y - f64::from(origin.y),
    );
    let inside = (0.0..f64::from(size.width)).contains(&at.0)
        && (0.0..f64::from(size.height)).contains(&at.1);
    Some((at, inside))
}

/// 托盘的勾、主窗口顶栏的按钮跟着悬浮窗开关
fn changed<R: Runtime>(app: &AppHandle<R>, open: bool) {
    tray::set_float_open(app, open);
    let _ = app.emit(OPEN_EVENT, open);
}

/// 关掉悬浮窗并释放它占的内存
pub fn close<R: Runtime>(app: &AppHandle<R>) {
    if let Some(window) = app.get_webview_window(LABEL) {
        let _ = window.destroy();
        changed(app, false);
    }
}

/// 进入悬浮窗（主窗口顶栏的按钮）：打开悬浮窗、收起主窗口
pub fn enter<R: Runtime>(app: &AppHandle<R>) {
    open(app);
    super::hide_main_window(app);
}

/// 托盘、快捷键：开着就关，关着就打开（主窗口不动）
pub fn toggle<R: Runtime>(app: &AppHandle<R>) {
    if is_open(app) {
        close(app);
    } else {
        open(app);
    }
}

/// 主窗口被关到托盘或最小化：计时中且开了「关掉主窗口时自动出现」就打开悬浮窗
pub fn main_window_left<R: Runtime>(app: &AppHandle<R>) {
    let Some(db) = app.try_state::<Db>() else {
        return;
    };
    let wanted = db
        .with(|conn| Ok(settings::get(conn)?.float_auto && sessions::running(conn)?.is_some()))
        .unwrap_or(false);
    if wanted {
        open(app);
    }
}

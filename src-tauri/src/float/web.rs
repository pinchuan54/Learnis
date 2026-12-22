//! 网页画的悬浮窗：一个透明的小窗口，页面（float.html）画内容、量自己多大、报告按在哪个部件上。
//!
//! 点击穿透（#64）：窗口比看得见的形状大一圈（投影、悬停放大、按钮展开的余量），鼠标在形状外面时
//! 页面打开穿透，点击直接落到下面的软件。穿透时页面收不到鼠标，由这里每隔一会儿看一眼鼠标，
//! 在窗口范围里就把位置发给页面，页面判断回到了形状上再关掉穿透。
//!
//! 最上层（#66）：同一个线程隔一会儿看一眼悬浮窗有没有被盖住，盖住了就放回最上层（`platform`）。

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread;
use std::time::Duration;

use tauri::{
    AppHandle, Emitter, Manager, Runtime, Theme, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
    WindowEvent,
};

use super::content::View;
use super::feed::{self, Signal};
use super::placement::{Point, Rect, Screen};
use super::stage::Part;
use super::{LABEL, is_open};
use crate::platform;

const VIEW_EVENT: &str = "float-view";
/// 窗口第一次摆好、显示出来了，页面开始播出现动画
const SHOWN_EVENT: &str = "float-shown";
/// 穿透时鼠标在窗口范围里的位置（窗口里的物理像素）
const CURSOR_EVENT: &str = "float-cursor";
const CURSOR_POLL: Duration = Duration::from_millis(16);
/// 非穿透状态下检查窗口层级的间隔（约 0.1 秒）
const TOPMOST_POLL: Duration = Duration::from_millis(96);
/// 穿透状态下每看这么多次鼠标，检查一次有没有被盖住（约 0.1 秒）
const TOPMOST_EVERY: u32 = 6;

/// 穿透开着
static PASSTHROUGH: AtomicBool = AtomicBool::new(false);
/// 每建一次悬浮窗加一，旧窗口的看鼠标线程见到变了就停
static GENERATION: AtomicU64 = AtomicU64::new(0);

/// 建窗口。先隐藏着，页面量好大小、窗口摆好后才显示（`feed`）
pub fn open<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<()> {
    let window = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("float.html".into()))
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
        .build()?;
    follow_system(app, &window);
    watch(window);
    Ok(())
}

/// 系统换了深浅色（配色「跟随系统」用，悬浮窗没设过主题，它的主题就是系统的）、改了显示缩放
fn follow_system<R: Runtime>(app: &AppHandle<R>, window: &WebviewWindow<R>) {
    let handle = app.clone();
    let dark = |theme| Signal::Dark(theme == Theme::Dark);
    feed::send(app, dark(window.theme().unwrap_or(Theme::Light)));
    window.on_window_event(move |event| match event {
        WindowEvent::ThemeChanged(theme) => feed::send(&handle, dark(*theme)),
        WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
            feed::send(&handle, Signal::Rescaled(*scale_factor));
        }
        _ => {}
    });
}

pub fn draw<R: Runtime>(app: &AppHandle<R>, view: &View) {
    let _ = app.emit_to(LABEL, VIEW_EVENT, view);
}

pub fn put<R: Runtime>(app: &AppHandle<R>, window: Rect) {
    if let Some(found) = app.get_webview_window(LABEL) {
        let whole = |value: f64| value as i32;
        platform::place_window(
            &found,
            (whole(window.x), whole(window.y)),
            (whole(window.width), whole(window.height)),
        );
    }
}

pub fn show<R: Runtime>(app: &AppHandle<R>) {
    if let Some(window) = app.get_webview_window(LABEL) {
        let _ = window.show();
        let _ = window.emit_to(LABEL, SHOWN_EVENT, ());
    }
}

pub fn screens<R: Runtime>(app: &AppHandle<R>) -> Vec<Screen> {
    let monitors = app.available_monitors().unwrap_or_default();
    let screen = |monitor: &tauri::Monitor| {
        let area = monitor.work_area();
        Screen {
            area: Rect {
                x: f64::from(area.position.x),
                y: f64::from(area.position.y),
                width: f64::from(area.size.width),
                height: f64::from(area.size.height),
            },
            dpr: monitor.scale_factor(),
        }
    };
    monitors.iter().map(screen).collect()
}

fn cursor<R: Runtime>(app: &AppHandle<R>) -> Option<Point> {
    let at = app.cursor_position().ok()?;
    Some(Point { x: at.x, y: at.y })
}

/// 在页面的 `part` 上按下了左键，`at` 是按在窗口里的哪一点（物理像素）。
/// 不能等命令到了再读鼠标：甩得快时鼠标已经不在那一点上，抓着的地方就偏了
pub fn press<R: Runtime>(app: &AppHandle<R>, part: Part, at: Point) {
    let window = app
        .get_webview_window(LABEL)
        .and_then(|window| window.outer_position().ok());
    if let Some(window) = window {
        let window = Point {
            x: f64::from(window.x),
            y: f64::from(window.y),
        };
        let cursor = Point {
            x: window.x + at.x,
            y: window.y + at.y,
        };
        feed::send(
            app,
            Signal::Press {
                part,
                cursor,
                window,
            },
        );
    }
}

pub fn drag<R: Runtime>(app: &AppHandle<R>) {
    if let Some(cursor) = cursor(app) {
        feed::send(app, Signal::Drag(cursor));
    }
}

pub fn release<R: Runtime>(app: &AppHandle<R>, part: Part) {
    if let Some(cursor) = cursor(app) {
        feed::send(app, Signal::Release(part, cursor));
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
        let Some(handle) = platform::float_handle(&window) else {
            return;
        };
        let (mut last, mut tick) = (None, 0u32);
        while GENERATION.load(Ordering::Relaxed) == generation && is_open(window.app_handle()) {
            if !PASSTHROUGH.load(Ordering::Relaxed) {
                (last, tick) = (None, 0);
                thread::sleep(TOPMOST_POLL);
                handle.keep_topmost();
                continue;
            }
            thread::sleep(CURSOR_POLL);
            tick = (tick + 1) % TOPMOST_EVERY;
            if tick == 0 {
                handle.keep_topmost();
            }
            let Some((at, inside)) = handle.cursor() else {
                continue;
            };
            if inside && last != Some(at) {
                let _ = window.emit_to(LABEL, CURSOR_EVENT, at);
            }
            last = Some(at);
        }
    });
}

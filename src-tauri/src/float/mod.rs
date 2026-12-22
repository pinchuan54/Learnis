//! 悬浮窗：透明、置顶、不出现在任务栏、点它不抢走下面软件焦点的小窗口，显示计时、开始 / 暂停。
//!
//! - 用时才建、关掉就销毁，不用时不占内存；
//! - 可以和主窗口同时出现；点主窗口顶栏的按钮进入时收起主窗口；
//! - 计时中把主窗口关到托盘或最小化时，按设置自动出现；
//! - 开关时发 `float-open` 事件（true / false），主窗口顶栏的按钮据此高亮。
//!
//! 显示什么在这里算好（`content`、`reading`），推给页面（`feed`），页面只管画。
//! 窗口的大小、位置和第一次显示由页面自己处理（它知道内容多大、贴在哪条边）。
//!
//! 点击穿透（#64）：窗口比看得见的形状大一圈（投影、悬停放大、按钮展开的余量），鼠标在形状外面时
//! 页面打开穿透，点击直接落到下面的软件。穿透时页面收不到鼠标，由这里每隔一会儿看一眼鼠标，
//! 在窗口范围里就把位置发给页面，页面判断回到了形状上再关掉穿透。
//!
//! 最上层（#66）：同一个线程隔一会儿看一眼悬浮窗有没有被盖住，盖住了就放回最上层（`platform`）。

mod colors;
mod content;
mod feed;
mod menu;
mod placement;
mod reading;
mod stage;

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread;
use std::time::Duration;

use serde_json::{Value, json};
use tauri::{
    AppHandle, Emitter, Manager, Runtime, Theme, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
    WindowEvent,
};

use crate::db::Db;
use crate::desktop::{self, DATA_CHANGED_EVENT, tray};
use crate::domain::sessions;
use crate::domain::settings::{self, Settings};
use crate::error::AppResult;
use crate::platform;
use feed::Signal;

pub const LABEL: &str = "float";
const OPEN_EVENT: &str = "float-open";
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

/// 程序启动时调用一次
pub fn setup<R: Runtime>(app: &AppHandle<R>) {
    feed::setup(app);
    app.on_menu_event(|app, event| menu::on_event(app, &event));
}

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
            follow_theme(app, &window);
            watch(window);
            changed(app, true);
        }
        Err(err) => eprintln!("打开悬浮窗失败：{err}"),
    }
}

/// 配色「跟随系统」用：悬浮窗没设过主题，它的主题就是系统的
fn follow_theme<R: Runtime>(app: &AppHandle<R>, window: &WebviewWindow<R>) {
    let handle = app.clone();
    let tell = move |theme| feed::send(&handle, Signal::Dark(theme == Theme::Dark));
    tell(window.theme().unwrap_or(Theme::Light));
    window.on_window_event(move |event| {
        if let WindowEvent::ThemeChanged(theme) = event {
            tell(*theme);
        }
    });
}

/// 页面加载好了，开始推内容给它
pub fn ready<R: Runtime>(app: &AppHandle<R>) {
    feed::send(app, Signal::Ready);
}

/// 点了开始 / 暂停：悬浮窗自己就看得见，不发通知。还没有计划就打开主窗口去建
pub fn toggle_timer<R: Runtime>(app: &AppHandle<R>) {
    desktop::switch_timer(app, true);
}

/// 弹出右键菜单，选完或关掉才返回
pub fn show_menu<R: Runtime>(app: &AppHandle<R>) -> AppResult<()> {
    match app.get_webview_window(LABEL) {
        Some(window) => menu::show(app, &window),
        None => Ok(()),
    }
}

/// 大小按 5% 一档
const SCALE_STEP: i64 = 5;

/// 调大小：加减 `by`（百分比）
pub fn zoom<R: Runtime>(app: &AppHandle<R>, by: i64) {
    save(app, |settings| {
        let (min, max) = settings::FLOAT_SCALE_RANGE.into_inner();
        let scale = (settings.float_scale + by).clamp(min, max);
        json!({ "floatScale": (scale + SCALE_STEP / 2) / SCALE_STEP * SCALE_STEP })
    });
}

/// 改设置，改完各处一起刷新
fn save<R: Runtime>(app: &AppHandle<R>, change: impl FnOnce(&Settings) -> Value) {
    let saved = app
        .state::<Db>()
        .with(|conn| settings::update(conn, &change(&settings::get(conn)?)));
    match saved {
        Ok(_) => {
            let _ = app.emit(DATA_CHANGED_EVENT, LABEL);
        }
        Err(err) => eprintln!("保存悬浮窗设置失败：{err}"),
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

/// 托盘的勾、主窗口顶栏的按钮跟着悬浮窗开关
fn changed<R: Runtime>(app: &AppHandle<R>, open: bool) {
    tray::set_float_open(app, open);
    let _ = app.emit(OPEN_EVENT, open);
}

/// 关掉悬浮窗并释放它占的内存
pub fn close<R: Runtime>(app: &AppHandle<R>) {
    if let Some(window) = app.get_webview_window(LABEL) {
        let _ = window.destroy();
        feed::send(app, Signal::Closed);
        changed(app, false);
    }
}

/// 进入悬浮窗（主窗口顶栏的按钮）：打开悬浮窗、收起主窗口
pub fn enter<R: Runtime>(app: &AppHandle<R>) {
    open(app);
    desktop::hide_main_window(app);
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

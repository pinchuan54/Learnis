//! 画面有两种：原生的（`native`）和网页的（`web`）。优先用原生的，系统画不了时换网页的，别处不用管是哪一种。
//!
//! 环境变量 `LEARNIS_FLOAT` 设成 `web` 或 `native` 可以指定用哪种（对比、排查问题用）。

use std::sync::Mutex;

use tauri::{AppHandle, Manager, Runtime};

use super::feed::Step;
use super::native::Native;
use super::placement::{Rect, Screen};
use super::{LABEL, menu, web};
use crate::error::AppResult;
use crate::{applog, platform};

/// 开着的原生画面
#[derive(Default)]
struct Current(Mutex<Option<Native>>);

pub fn setup<R: Runtime>(app: &AppHandle<R>) {
    app.manage(Current::default());
}

/// 对开着的原生画面做一件事；没有就是空
fn native<R: Runtime, T>(app: &AppHandle<R>, act: impl FnOnce(&mut Option<Native>) -> T) -> T {
    let current = app.state::<Current>();
    let mut current = current.0.lock().unwrap_or_else(|err| err.into_inner());
    act(&mut current)
}

pub fn is_open<R: Runtime>(app: &AppHandle<R>) -> bool {
    native(app, |native| native.is_some()) || app.get_webview_window(LABEL).is_some()
}

pub fn open<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<()> {
    if std::env::var("LEARNIS_FLOAT").is_ok_and(|kind| kind == "native") {
        match Native::open(app) {
            Ok(opened) => {
                native(app, |native| *native = Some(opened));
                return Ok(());
            }
            Err(err) => applog::write(&format!("原生悬浮窗打不开，换成网页的：{err}")),
        }
    }
    web::open(app)
}

/// 关掉并释放占的内存；本来就没开时返回 false
pub fn close<R: Runtime>(app: &AppHandle<R>) -> bool {
    // 先取出来再丢掉：关窗口要一会儿，不能一直占着锁
    let closed = native(app, Option::take).is_some();
    let window = app.get_webview_window(LABEL);
    if let Some(window) = &window {
        let _ = window.destroy();
    }
    closed || window.is_some()
}

/// 原生的画到一半画不下去了
pub fn fall_back<R: Runtime>(app: &AppHandle<R>, reason: &str) {
    applog::write(&format!("原生悬浮窗画不了，换成网页的：{reason}"));
    native(app, Option::take);
    if let Err(err) = web::open(app) {
        applog::write(&format!("打开悬浮窗失败：{err}"));
    }
}

/// 后端算好的一步交给画面去做
pub fn apply<R: Runtime>(app: &AppHandle<R>, step: Step) {
    let left = native(app, |native| match native {
        Some(native) => {
            native.send(step);
            None
        }
        None => Some(step),
    });
    if let Some(step) = left {
        web::apply(app, &step);
    }
}

/// 在鼠标处弹出右键菜单，选完或关掉才返回
pub fn show_menu<R: Runtime>(app: &AppHandle<R>) -> AppResult<()> {
    let items = menu::items(app)?;
    if let Some(window) = app.get_webview_window(LABEL) {
        return menu::popup(&window, &items);
    }
    if let Some(id) = platform::popup_menu(&items) {
        menu::pick(app, &id);
    }
    Ok(())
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

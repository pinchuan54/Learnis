//! 悬浮窗：透明、置顶、不出现在任务栏、点它不抢走下面软件焦点的小窗口，显示计时、开始 / 暂停。
//!
//! - 用时才建、关掉就销毁，不用时不占内存；
//! - 可以和主窗口同时出现；点主窗口顶栏的按钮进入时收起主窗口；
//! - 计时中把主窗口关到托盘或最小化时，按设置自动出现；
//! - 开关时发 `float-open` 事件（true / false），主窗口顶栏的按钮据此高亮。
//!
//! 一个线程（`feed`）管着它的全部状态：显示什么（`content`、`reading`）、窗口在哪多大（`stage`、`placement`）。
//! 画面（`web`）只做三件事：把推来的内容画出来，把窗口摆到指定的地方，报告按在哪、自己多大。

mod colors;
mod content;
mod feed;
mod menu;
mod placement;
mod reading;
mod stage;
mod web;

use serde_json::{Value, json};
use tauri::{AppHandle, Emitter, Manager, Runtime};

use crate::db::Db;
use crate::desktop::{self, DATA_CHANGED_EVENT, main_window, tray};
use crate::domain::sessions;
use crate::domain::settings::{self, Settings};
use crate::error::AppResult;
use feed::Signal;
pub use placement::{Placement, Point};
pub use stage::{Part, Shape};
pub use web::{drag, press, release, set_passthrough};

pub const LABEL: &str = "float";
const OPEN_EVENT: &str = "float-open";
/// 位置存在设置表里，用自己的键
const PLACEMENT_KEY: &str = "float-placement";

/// 程序启动时调用一次
pub fn setup<R: Runtime>(app: &AppHandle<R>) {
    feed::setup(app);
    app.on_menu_event(|app, event| menu::on_event(app, &event));
}

pub fn is_open<R: Runtime>(app: &AppHandle<R>) -> bool {
    app.get_webview_window(LABEL).is_some()
}

/// 打开悬浮窗（已经开着就不动）
pub fn open<R: Runtime>(app: &AppHandle<R>) {
    if is_open(app) {
        return;
    }
    match web::open(app) {
        Ok(()) => changed(app, true),
        Err(err) => eprintln!("打开悬浮窗失败：{err}"),
    }
}

/// 画面准备好了，开始推内容给它
pub fn ready<R: Runtime>(app: &AppHandle<R>) {
    feed::send(app, Signal::Ready);
}

/// 画面量好了自己多大，据此摆窗口
pub fn fit<R: Runtime>(app: &AppHandle<R>, shape: Shape) {
    feed::send(app, Signal::Fit(shape));
}

/// v0.3.8 以前位置存在网页里，主窗口打开时交过来。已经有新位置就不管它
pub fn import_placement<R: Runtime>(app: &AppHandle<R>, placement: Placement) -> AppResult<()> {
    let taken = app.state::<Db>().with(|conn| {
        let taken = settings::load::<Placement>(conn, PLACEMENT_KEY)?.is_none();
        if taken {
            settings::save(conn, PLACEMENT_KEY, &placement)?;
        }
        Ok(taken)
    })?;
    if taken {
        feed::send(app, Signal::Placed(placement));
    }
    Ok(())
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

/// 调大小：加减 `by`（百分比）
pub fn zoom<R: Runtime>(app: &AppHandle<R>, by: i64) {
    save(
        app,
        |settings| json!({ "floatScale": stage::snap_scale((settings.float_scale + by) as f64) }),
    );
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
    main_window::leave(app);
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

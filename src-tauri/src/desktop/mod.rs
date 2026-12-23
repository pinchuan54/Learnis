//! 桌面端系统集成：托盘、全局快捷键、悬浮窗、计时监视与系统通知、倒计时归零提醒、离开时自动暂停、关闭到托盘、开机自启、检查更新。

pub mod away;
pub mod hotkey;
pub mod main_window;
pub mod material;
pub mod reminder;
pub mod startup;
pub mod tray;
pub mod updater;
mod watcher;

use tauri::{AppHandle, Emitter, Manager, Runtime};
use tauri_plugin_notification::NotificationExt;

use crate::db::Db;
use crate::domain::{Ctx, plans, sessions, settings};
use crate::error::AppResult;
use crate::float;
use crate::platform::{self, Reply};

/// 计时状态在主窗口之外发生变化（托盘、快捷键、悬浮窗、通知里的按钮、离开时自动暂停、跨天）时通知各处刷新
pub const TIMER_CHANGED_EVENT: &str = "timer-changed";
/// 改了数据的一方通知其他地方刷新：主窗口页面改完后发（带自己的标签，自己不用再刷新），悬浮窗改设置后也发
pub const DATA_CHANGED_EVENT: &str = "data-changed";

pub fn setup<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<()> {
    app.plugin(startup::plugin(app))?;
    float::setup(app);
    startup::show_main_window_on_launch(app);
    startup::refresh_autostart(app);
    tray::create(app)?;
    startup::open_float_on_launch(app);
    if let Err(err) = hotkey::register_from_settings(app) {
        eprintln!("注册全局快捷键失败：{err}");
    }
    watcher::spawn(app.clone());
    Ok(())
}

/// 主窗口当前是否在前台（在前台时不必再弹系统通知）
fn main_window_focused<R: Runtime>(app: &AppHandle<R>) -> bool {
    app.get_webview_window("main")
        .map(|window| window.is_visible().unwrap_or(false) && window.is_focused().unwrap_or(false))
        .unwrap_or(false)
}

pub fn notify<R: Runtime>(app: &AppHandle<R>, title: &str, body: &str) {
    if let Err(err) = app.notification().builder().title(title).body(body).show() {
        eprintln!("发送系统通知失败：{err}");
    }
}

/// 要用户选择的提醒（归零提醒、离开卡片）：界面里已经弹出卡片，窗口不在前台时再闪烁任务栏按钮、
/// 发带按钮的系统通知。`actions` 是（标识, 按钮文字），点了按钮 `respond` 收到标识，
/// 关掉通知收到 `None`；点通知本身打开主窗口，在界面里选。
fn alert<R: Runtime>(
    app: &AppHandle<R>,
    title: &str,
    body: &str,
    actions: &[(&str, &str)],
    respond: impl Fn(&AppHandle<R>, Option<&str>) + Send + 'static,
) {
    if main_window_focused(app) {
        return;
    }
    if let Some(window) = app.get_webview_window("main")
        && window.is_visible().unwrap_or(false)
    {
        let _ = window.request_user_attention(Some(tauri::UserAttentionType::Informational));
    }
    let handle = app.clone();
    let sent = platform::notify_with_actions(app, title, body, actions, move |reply| match reply {
        Reply::Action(action) => respond(&handle, Some(action)),
        Reply::Open => main_window::show(&handle),
        Reply::Dismissed => respond(&handle, None),
    });
    if !sent {
        notify(app, title, &format!("{body}。打开 Learnis 选择"));
    }
}

/// 通知前端刷新，并立即刷新托盘
pub fn emit_timer_changed<R: Runtime>(app: &AppHandle<R>) {
    let _ = app.emit(TIMER_CHANGED_EVENT, ());
    watcher::refresh_now(app);
}

/// 关闭窗口时是否缩到托盘
pub fn close_to_tray<R: Runtime>(app: &AppHandle<R>) -> bool {
    app.try_state::<Db>()
        .and_then(|db| db.with(|conn| settings::get(conn)).ok())
        .map(|settings| settings.close_to_tray)
        .unwrap_or(false)
}

enum Toggled {
    Started(String),
    Stopped,
    NoPlan,
}

/// 托盘、快捷键切换计时：主窗口不在前台时发个通知，不然看不到有没有生效
pub fn toggle_timer<R: Runtime>(app: &AppHandle<R>) {
    switch_timer(app, main_window_focused(app));
}

/// 切换计时：正在计时则暂停，否则开始最近使用的计划。`quiet` 时开始、暂停都不发通知
pub fn switch_timer<R: Runtime>(app: &AppHandle<R>, quiet: bool) {
    let db = app.state::<Db>();
    let result: AppResult<Toggled> = db.with(|conn| {
        let ctx = Ctx::load(conn)?;
        if sessions::running(conn)?.is_some() {
            sessions::stop(conn, &ctx)?;
            return Ok(Toggled::Stopped);
        }
        match plans::last_used(conn)? {
            Some(plan) => {
                sessions::start(conn, &ctx, plan.id)?;
                Ok(Toggled::Started(plan.name))
            }
            None => Ok(Toggled::NoPlan),
        }
    });

    match result {
        Ok(Toggled::Started(name)) if !quiet => {
            notify(app, "开始计时", &format!("正在学习：{name}"))
        }
        Ok(Toggled::Stopped) if !quiet => notify(app, "已暂停计时", "随时按快捷键继续"),
        Ok(Toggled::NoPlan) => main_window::show(app),
        Err(err) => notify(app, "无法切换计时", &err.to_string()),
        _ => {}
    }
    emit_timer_changed(app);
}

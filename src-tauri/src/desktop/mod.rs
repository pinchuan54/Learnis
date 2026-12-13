//! 桌面端系统集成：托盘、全局快捷键、悬浮窗、计时监视与系统通知、倒计时归零提醒、离开时自动暂停、关闭到托盘、开机自启、检查更新。

pub mod away;
pub mod float;
pub mod hotkey;
mod idle;
pub mod material;
pub mod reminder;
pub mod startup;
#[cfg(target_os = "windows")]
mod topmost;
mod tray;
pub mod updater;
mod watcher;

use std::sync::atomic::{AtomicU8, Ordering};

use tauri::{AppHandle, Emitter, Manager, Runtime, WebviewWindowBuilder};
use tauri_plugin_notification::NotificationExt;

use crate::db::Db;
use crate::domain::{Ctx, plans, sessions, settings};
use crate::error::AppResult;

/// 计时状态在界面之外发生变化（托盘、快捷键、通知里的按钮、离开时自动暂停）时通知前端刷新
pub const TIMER_CHANGED_EVENT: &str = "timer-changed";
/// 主窗口显示 / 隐藏（含最小化）状态变化时通知主窗口前端暂停或恢复渲染
const WINDOW_VISIBILITY_EVENT: &str = "window-visibility";

/// 记录上一次通知主窗口的可见性（0 未知 / 1 隐藏 / 2 可见），避免拖动缩放期间重复发事件
static MAIN_VISIBILITY: AtomicU8 = AtomicU8::new(0);

pub fn setup<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<()> {
    // 主窗口在配置里默认隐藏：先开材质（窗口是透明的），再决定是否显示，避免静默启动时窗口闪一下
    material::sync(app);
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

/// 显示并聚焦主窗口（悬浮窗开着就照旧开着）；主窗口不在了就按配置重新建一个（#64）
pub fn show_main_window<R: Runtime>(app: &AppHandle<R>) {
    let window = app.get_webview_window("main").or_else(|| {
        let config = app
            .config()
            .app
            .windows
            .iter()
            .find(|w| w.label == "main")?;
        let window = WebviewWindowBuilder::from_config(app, config)
            .and_then(|builder| builder.build())
            .ok()?;
        material::sync(app);
        Some(window)
    });
    if let Some(window) = window {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
        notify_main_visibility(app, true);
    }
}

/// 隐藏主窗口到托盘并通知前端暂停后台渲染
pub fn hide_main_window<R: Runtime>(app: &AppHandle<R>) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.hide();
        notify_main_visibility(app, false);
    }
}

/// 仅在主窗口可见性实际切换时向前端广播事件
pub fn notify_main_visibility<R: Runtime>(app: &AppHandle<R>, visible: bool) {
    let next = if visible { 2 } else { 1 };
    if MAIN_VISIBILITY.swap(next, Ordering::Relaxed) != next {
        let _ = app.emit_to("main", WINDOW_VISIBILITY_EVENT, visible);
    }
}

/// 主窗口销毁后重置可见性记录，重建时能重新通知前端
pub fn reset_main_visibility() {
    MAIN_VISIBILITY.store(0, Ordering::Relaxed);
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
    notify_with_actions(app, title, body, actions, respond);
}

/// Windows：带提示音、停留在屏幕上直到处理、带按钮的通知。
/// 通知插件不支持这些选项，所以直接使用它底层的 notify-rust。
#[cfg(windows)]
fn notify_with_actions<R: Runtime>(
    app: &AppHandle<R>,
    title: &str,
    body: &str,
    actions: &[(&str, &str)],
    respond: impl Fn(&AppHandle<R>, Option<&str>) + Send + 'static,
) {
    use notify_rust::{Notification, NotificationResponse, Timeout, Urgency};

    let mut toast = Notification::new();
    toast
        .summary(title)
        .body(body)
        .sound_name("Reminder")
        // 长时间显示；Critical 对应 Windows 的提醒场景，停留在屏幕上直到用户处理
        .timeout(Timeout::Never)
        .urgency(Urgency::Critical);
    for (id, label) in actions {
        toast.action(id, label);
    }
    if let Some(app_id) = installed_app_id(app) {
        toast.app_id(&app_id);
    }

    let handle = match toast.show() {
        Ok(handle) => handle,
        Err(err) => {
            // 界面里的卡片和任务栏闪烁仍然有效
            eprintln!("发送系统通知失败：{err}");
            return;
        }
    };
    let app = app.clone();
    let spawned = std::thread::Builder::new()
        .name("alert".into())
        .spawn(move || {
            let _ = handle.wait_for_response(|response: &NotificationResponse| match response {
                NotificationResponse::Action(action) => respond(&app, Some(action)),
                NotificationResponse::Default => show_main_window(&app),
                _ => respond(&app, None),
            });
        });
    if let Err(err) = spawned {
        eprintln!("等待系统通知的响应失败：{err}");
    }
}

/// 安装版用应用标识显示通知（安装程序已在开始菜单快捷方式里登记）；
/// 开发构建没有登记，返回 `None`，由 notify-rust 借用 PowerShell 的标识。与通知插件的做法一致。
#[cfg(windows)]
fn installed_app_id<R: Runtime>(app: &AppHandle<R>) -> Option<String> {
    use std::path::Path;

    let exe = tauri::utils::platform::current_exe().ok()?;
    let dir = exe.parent()?;
    let dev_build = ["debug", "release"]
        .iter()
        .any(|profile| dir.ends_with(Path::new("target").join(profile)));
    (!dev_build).then(|| app.config().identifier.clone())
}

/// 其他平台：普通系统通知，在界面里选择
#[cfg(not(windows))]
fn notify_with_actions<R: Runtime>(
    app: &AppHandle<R>,
    title: &str,
    body: &str,
    _actions: &[(&str, &str)],
    _respond: impl Fn(&AppHandle<R>, Option<&str>) + Send + 'static,
) {
    notify(app, title, &format!("{body}。打开 Learnis 选择"));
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

/// 切换计时：正在计时则暂停，否则开始最近使用的计划（托盘与快捷键共用）
pub fn toggle_timer<R: Runtime>(app: &AppHandle<R>) {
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

    let quiet = main_window_focused(app);
    match result {
        Ok(Toggled::Started(name)) if !quiet => {
            notify(app, "开始计时", &format!("正在学习：{name}"))
        }
        Ok(Toggled::Stopped) if !quiet => notify(app, "已暂停计时", "随时按快捷键继续"),
        Ok(Toggled::NoPlan) => show_main_window(app),
        Err(err) => notify(app, "无法切换计时", &err.to_string()),
        _ => {}
    }
    emit_timer_changed(app);
}

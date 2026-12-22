//! Learnis 桌面端核心。
//!
//! - `db`：SQLite 连接与表结构迁移
//! - `time`：时区、日界线与跨天切分
//! - `domain`：计划分配、计时、调整、待办、设置等业务逻辑（与界面无关，配单元测试）
//! - `commands`：暴露给前端的命令
//! - `desktop`：托盘、全局快捷键、计时监视与通知（仅桌面端）
//! - `float`：悬浮窗显示什么、放在哪里、窗口（仅桌面端）
//! - `platform`：和操作系统直接打交道的代码，每个平台一份实现，接口一样。别处不判断平台

mod applog;
mod commands;
mod db;
#[cfg(desktop)]
mod desktop;
mod domain;
mod error;
#[cfg(desktop)]
mod float;
mod platform;
mod time;

use tauri::Manager;

use crate::db::Db;
use crate::domain::{Ctx, adjustments, settings};

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default();

    // 单实例必须最先注册：重复打开时直接唤起已有窗口
    #[cfg(desktop)]
    let builder = builder
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            desktop::show_main_window(app);
        }))
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        // 检查更新、开机自启都只由后端命令调用，前端不直接使用插件，所以不需要额外权限
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(desktop::startup::plugin())
        // 主窗口：设置为「关闭到托盘」时关闭只是隐藏；关到托盘或最小化时按设置打开悬浮窗
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::Destroyed = event {
                applog::write(&format!("窗口 {} 已销毁", window.label()));
                if window.label() == "main" {
                    desktop::reset_main_visibility();
                }
            }
            if window.label() != "main" {
                return;
            }
            let app = window.app_handle();
            match event {
                tauri::WindowEvent::CloseRequested { api, .. } if desktop::close_to_tray(app) => {
                    api.prevent_close();
                    desktop::hide_main_window(app);
                    float::main_window_left(app);
                }
                tauri::WindowEvent::Resized(_) => {
                    let minimized = window.is_minimized().unwrap_or(false);
                    let visible = window.is_visible().unwrap_or(false) && !minimized;
                    desktop::notify_main_visibility(app, visible);
                    if minimized {
                        float::main_window_left(app);
                    }
                }
                _ => {}
            }
        });

    builder
        .plugin(tauri_plugin_notification::init())
        .setup(|app| {
            applog::init(app.path().app_log_dir()?);
            applog::write(&format!("启动 v{}", app.package_info().version));
            let db = open_database(app.handle())?;
            app.manage(db);
            #[cfg(desktop)]
            desktop::setup(app.handle())?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_clock,
            commands::get_settings,
            commands::update_settings,
            commands::list_timezones,
            commands::list_plans,
            commands::preview_plan,
            commands::create_plan,
            commands::update_plan,
            commands::set_plan_archived,
            commands::delete_plan,
            commands::get_month,
            commands::get_day,
            commands::get_timer_status,
            commands::start_timer,
            commands::stop_timer,
            commands::add_correction,
            commands::clear_correction,
            commands::add_session,
            commands::update_session,
            commands::delete_session,
            commands::list_pending,
            commands::adjust_day,
            commands::undo_adjustment,
            commands::create_todo,
            commands::update_todo,
            commands::delete_todo,
            commands::reorder_todos,
            commands::open_project_page,
            #[cfg(desktop)]
            commands::check_update,
            #[cfg(desktop)]
            commands::install_update,
            #[cfg(desktop)]
            commands::get_countdown_reminder,
            #[cfg(desktop)]
            commands::answer_countdown_reminder,
            #[cfg(desktop)]
            commands::get_away,
            #[cfg(desktop)]
            commands::answer_away,
            #[cfg(desktop)]
            commands::get_autostart,
            #[cfg(desktop)]
            commands::set_autostart,
            #[cfg(desktop)]
            commands::enter_float,
            #[cfg(desktop)]
            commands::float_ready,
            #[cfg(desktop)]
            commands::fit_float,
            #[cfg(desktop)]
            commands::press_float,
            #[cfg(desktop)]
            commands::drag_float,
            #[cfg(desktop)]
            commands::release_float,
            #[cfg(desktop)]
            commands::import_float_placement,
            #[cfg(desktop)]
            commands::toggle_float_timer,
            #[cfg(desktop)]
            commands::show_float_menu,
            #[cfg(desktop)]
            commands::zoom_float,
            #[cfg(desktop)]
            commands::float_is_open,
            #[cfg(desktop)]
            commands::set_float_passthrough,
            #[cfg(desktop)]
            commands::open_main_window,
            #[cfg(desktop)]
            commands::sync_window_material,
        ])
        .build(tauri::generate_context!())
        .expect("启动 Learnis 失败")
        .run(|_app, event| match event {
            // 窗口都关了也不退出，托盘还在（「打开 Learnis」会重新建主窗口）；
            // 只有托盘「退出」、安装更新这类程序自己发起的退出才真的退出（#64）
            tauri::RunEvent::ExitRequested {
                code: None, api, ..
            } => {
                applog::write("窗口都关了，继续留在托盘");
                api.prevent_exit();
            }
            tauri::RunEvent::ExitRequested {
                code: Some(code), ..
            } => applog::write(&format!("退出（{code}）")),
            _ => {}
        });
}

/// 打开应用数据目录下的数据库。开发版使用单独的文件，避免影响正式数据。
fn open_database(app: &tauri::AppHandle) -> Result<Db, Box<dyn std::error::Error>> {
    let dir = app.path().app_data_dir()?;
    std::fs::create_dir_all(&dir)?;
    let file = if cfg!(debug_assertions) {
        "learnis-dev.db"
    } else {
        "learnis.db"
    };
    let db = Db::open(&dir.join(file))?;

    // 启动时按「未达标默认处理方式」处理之前挂起的时长；失败不影响启动
    let resolved = db.with(|conn| {
        let default = settings::get(conn)?.shortfall_default;
        let ctx = Ctx::load(conn)?;
        adjustments::auto_resolve(conn, &ctx, default)
    });
    if let Err(err) = resolved {
        eprintln!("自动处理未达标时长失败：{err}");
    }
    Ok(db)
}

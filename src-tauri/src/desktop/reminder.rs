//! 倒计时归零提醒：今天的目标学完时提醒，由用户选择继续学习或暂停计时。
//! 计时从不自动停下，没有用户同意就不暂停（#28）。
//!
//! - 界面里弹出提醒面板，等用户选择；窗口隐藏在托盘时也会准备好，打开窗口就能看到；
//! - 窗口不在前台时再发系统通知并闪烁任务栏按钮。Windows 上的通知带提示音、
//!   停留在屏幕上直到处理，并带「继续学习 / 暂停计时」按钮。

use std::sync::Mutex;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, Runtime};

use super::emit_timer_changed;
use super::watcher::format_minutes;
use crate::db::Db;
use crate::domain::{Ctx, sessions};
use crate::error::AppResult;

/// 提醒出现或被处理后通知前端刷新
pub const COUNTDOWN_REMINDER_EVENT: &str = "countdown-reminder";

/// 等待用户处理的归零提醒
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CountdownReminder {
    /// 提醒针对的那次计时
    pub session_id: i64,
    pub plan_name: String,
    pub target_minutes: i64,
}

const ACTION_CONTINUE: &str = "continue";
const ACTION_PAUSE: &str = "pause";

static PENDING: Mutex<Option<CountdownReminder>> = Mutex::new(None);

/// 当前等待处理的提醒
pub fn pending() -> Option<CountdownReminder> {
    PENDING.lock().ok().and_then(|guard| guard.clone())
}

/// 按条件清除等待中的提醒，返回是否清除了
fn clear_pending_if(condition: impl FnOnce(&CountdownReminder) -> bool) -> bool {
    let Ok(mut guard) = PENDING.lock() else {
        return false;
    };
    if guard.as_ref().is_some_and(condition) {
        *guard = None;
        return true;
    }
    false
}

/// 发出提醒。会调用窗口与通知接口，不能在持有其他锁时调用。
pub fn show<R: Runtime>(app: &AppHandle<R>, reminder: CountdownReminder) {
    if let Ok(mut guard) = PENDING.lock() {
        *guard = Some(reminder.clone());
    }
    let _ = app.emit(COUNTDOWN_REMINDER_EVENT, ());

    let body = format!(
        "{} 今天的 {}已经学完，计时还在继续",
        reminder.plan_name,
        format_minutes(reminder.target_minutes)
    );
    let session_id = reminder.session_id;
    super::alert(
        app,
        "今天的目标完成了",
        &body,
        &[(ACTION_CONTINUE, "继续学习"), (ACTION_PAUSE, "暂停计时")],
        // 关掉通知视为继续学习
        move |app, action| {
            if let Err(err) = answer(app, session_id, action == Some(ACTION_PAUSE)) {
                super::notify(app, "无法暂停计时", &err.to_string());
            }
        },
    );
}

/// 提醒针对的计时已经结束（或换了一次计时）时收起提醒
pub fn dismiss_stale<R: Runtime>(app: &AppHandle<R>, running_session: Option<i64>) {
    if clear_pending_if(|reminder| Some(reminder.session_id) != running_session) {
        let _ = app.emit(COUNTDOWN_REMINDER_EVENT, ());
    }
}

/// 用户处理提醒：`pause` 为真时暂停提醒针对的那次计时，否则继续学习
pub fn answer<R: Runtime>(app: &AppHandle<R>, session_id: i64, pause: bool) -> AppResult<()> {
    clear_pending_if(|reminder| reminder.session_id == session_id);
    let stopped = pause && {
        let db = app.state::<Db>();
        db.with(|conn| {
            let ctx = Ctx::load(conn)?;
            sessions::stop_if_running(conn, &ctx, session_id)
        })?
    };
    let _ = app.emit(COUNTDOWN_REMINDER_EVENT, ());
    if stopped {
        emit_timer_changed(app);
    }
    Ok(())
}

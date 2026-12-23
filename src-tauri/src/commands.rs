//! 前端可调用的命令。只做参数传递，业务逻辑都在 `domain` 中。
//!
//! 命令均为 async，在后台线程执行，不阻塞界面。

use serde_json::Value;
use tauri::{AppHandle, Runtime, State};

use crate::db::Db;
#[cfg(desktop)]
use crate::desktop;
use crate::domain::model::{
    AdjustRequest, Adjustment, AllocationPreview, Clock, DayDetail, MonthOverview,
    PendingShortfall, Plan, PlanInput, PlanSummary, Session, SessionInput, TimerStatus, Todo,
    TodoInput, TodoPatch,
};
use crate::domain::settings::Settings;
use crate::domain::{Ctx, adjustments, corrections, overview, plans, sessions, settings, todos};
use crate::error::{AppError, AppResult};
#[cfg(desktop)]
use crate::float;
use crate::time::parse_date;

// ---------- 时间与设置 ----------

#[tauri::command]
pub async fn get_clock(db: State<'_, Db>) -> AppResult<Clock> {
    db.with(|conn| Ok(overview::clock(&Ctx::load(conn)?)))
}

#[tauri::command]
pub async fn get_settings(db: State<'_, Db>) -> AppResult<Settings> {
    db.with(|conn| settings::get(conn))
}

/// 更新设置。修改快捷键（开始 / 暂停、悬浮窗）时先尝试注册，
/// 注册失败（格式错误、两个相同或被占用）则不保存并恢复原来的快捷键。
#[tauri::command]
pub async fn update_settings<R: Runtime>(
    app: AppHandle<R>,
    db: State<'_, Db>,
    patch: Value,
) -> AppResult<Settings> {
    let previous = db.with(|conn| settings::get(conn))?;
    let pick = |key: &str, old: &str| {
        patch
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or(old)
            .to_owned()
    };
    let hotkeys = (
        pick("toggleHotkey", &previous.toggle_hotkey),
        pick("floatHotkey", &previous.float_hotkey),
    );
    let hotkey_changed = hotkeys.0 != previous.toggle_hotkey || hotkeys.1 != previous.float_hotkey;

    #[cfg(desktop)]
    let restore = || {
        let _ = desktop::hotkey::register(&app, &previous.toggle_hotkey, &previous.float_hotkey);
    };
    #[cfg(desktop)]
    if hotkey_changed && let Err(err) = desktop::hotkey::register(&app, &hotkeys.0, &hotkeys.1) {
        restore();
        return Err(err);
    }

    let saved = db.with(|conn| settings::update(conn, &patch));
    #[cfg(desktop)]
    if saved.is_err() && hotkey_changed {
        restore();
    }
    #[cfg(not(desktop))]
    let _ = (&app, hotkey_changed);
    saved
}

/// 可选的 IANA 时区列表
#[tauri::command]
pub async fn list_timezones() -> Vec<&'static str> {
    chrono_tz::TZ_VARIANTS.iter().map(|tz| tz.name()).collect()
}

// ---------- 计划 ----------

#[tauri::command]
pub async fn list_plans(db: State<'_, Db>, include_archived: bool) -> AppResult<Vec<PlanSummary>> {
    db.with(|conn| plans::list_summaries(conn, &Ctx::load(conn)?, include_archived))
}

#[tauri::command]
pub async fn preview_plan(input: PlanInput) -> AppResult<AllocationPreview> {
    plans::preview(&input)
}

#[tauri::command]
pub async fn create_plan(db: State<'_, Db>, input: PlanInput) -> AppResult<Plan> {
    db.with(|conn| {
        let ctx = Ctx::load(conn)?;
        plans::create(conn, &ctx, &input)
    })
}

#[tauri::command]
pub async fn update_plan(db: State<'_, Db>, id: i64, input: PlanInput) -> AppResult<Plan> {
    db.with(|conn| {
        let ctx = Ctx::load(conn)?;
        plans::update(conn, &ctx, id, &input)
    })
}

#[tauri::command]
pub async fn set_plan_archived(db: State<'_, Db>, id: i64, archived: bool) -> AppResult<Plan> {
    db.with(|conn| plans::set_archived(conn, &Ctx::load(conn)?, id, archived))
}

#[tauri::command]
pub async fn delete_plan(db: State<'_, Db>, id: i64) -> AppResult<()> {
    db.with(|conn| plans::delete(conn, id))
}

// ---------- 概览 ----------

#[tauri::command]
pub async fn get_month(db: State<'_, Db>, year: i32, month: u32) -> AppResult<MonthOverview> {
    db.with(|conn| overview::month(conn, &Ctx::load(conn)?, year, month))
}

#[tauri::command]
pub async fn get_day(db: State<'_, Db>, date: String) -> AppResult<DayDetail> {
    db.with(|conn| overview::day(conn, &Ctx::load(conn)?, &date))
}

// ---------- 计时与学习记录 ----------

#[tauri::command]
pub async fn get_timer_status(db: State<'_, Db>) -> AppResult<TimerStatus> {
    db.with(|conn| overview::timer_status(conn, &Ctx::load(conn)?))
}

#[tauri::command]
pub async fn start_timer(db: State<'_, Db>, plan_id: i64) -> AppResult<TimerStatus> {
    db.with(|conn| {
        let ctx = Ctx::load(conn)?;
        sessions::start(conn, &ctx, plan_id)?;
        overview::timer_status(conn, &ctx)
    })
}

#[tauri::command]
pub async fn stop_timer(db: State<'_, Db>) -> AppResult<TimerStatus> {
    db.with(|conn| {
        let ctx = Ctx::load(conn)?;
        sessions::stop(conn, &ctx)?;
        overview::timer_status(conn, &ctx)
    })
}

/// 拖动计时器后记一笔手动修正（秒）。`resume` 为真时（按住前计时在走）接着开始新的一段计时：
/// 按住期间计时已经暂停，调整用掉的时间不计入。两步在同一次调用里完成。
#[tauri::command]
pub async fn add_correction(
    db: State<'_, Db>,
    plan_id: i64,
    seconds: i64,
    resume: bool,
) -> AppResult<TimerStatus> {
    db.with(|conn| {
        let ctx = Ctx::load(conn)?;
        if seconds != 0 {
            corrections::add_today(conn, &ctx, plan_id, seconds)?;
        }
        if resume && sessions::running(conn)?.is_none() {
            sessions::start(conn, &ctx, plan_id)?;
        }
        overview::timer_status(conn, &ctx)
    })
}

/// 删除某天的手动修正
#[tauri::command]
pub async fn clear_correction(db: State<'_, Db>, plan_id: i64, date: String) -> AppResult<()> {
    db.with(|conn| corrections::clear(conn, plan_id, parse_date(&date)?))
}

#[tauri::command]
pub async fn add_session(db: State<'_, Db>, input: SessionInput) -> AppResult<Session> {
    db.with(|conn| sessions::add_manual(conn, &Ctx::load(conn)?, &input))
}

#[tauri::command]
pub async fn update_session(db: State<'_, Db>, id: i64, input: SessionInput) -> AppResult<Session> {
    db.with(|conn| sessions::update(conn, &Ctx::load(conn)?, id, &input))
}

#[tauri::command]
pub async fn delete_session(db: State<'_, Db>, id: i64) -> AppResult<()> {
    db.with(|conn| sessions::delete(conn, id))
}

// ---------- 未达标与调整 ----------

#[tauri::command]
pub async fn list_pending(db: State<'_, Db>) -> AppResult<Vec<PendingShortfall>> {
    db.with(|conn| adjustments::pending(conn, &Ctx::load(conn)?))
}

#[tauri::command]
pub async fn adjust_day(db: State<'_, Db>, request: AdjustRequest) -> AppResult<Adjustment> {
    db.with(|conn| {
        let ctx = Ctx::load(conn)?;
        adjustments::adjust(conn, &ctx, &request, false)
    })
}

#[tauri::command]
pub async fn undo_adjustment(db: State<'_, Db>, id: i64) -> AppResult<()> {
    db.with(|conn| adjustments::undo(conn, id))
}

// ---------- 待办 ----------

#[tauri::command]
pub async fn create_todo(db: State<'_, Db>, input: TodoInput) -> AppResult<Todo> {
    db.with(|conn| todos::create(conn, &Ctx::load(conn)?, &input))
}

#[tauri::command]
pub async fn update_todo(db: State<'_, Db>, id: i64, patch: TodoPatch) -> AppResult<Todo> {
    db.with(|conn| todos::update(conn, &Ctx::load(conn)?, id, &patch))
}

#[tauri::command]
pub async fn delete_todo(db: State<'_, Db>, id: i64) -> AppResult<()> {
    db.with(|conn| todos::delete(conn, id))
}

#[tauri::command]
pub async fn reorder_todos(db: State<'_, Db>, date: String, ids: Vec<i64>) -> AppResult<Vec<Todo>> {
    db.with(|conn| {
        let ctx = Ctx::load(conn)?;
        todos::reorder(conn, &ctx, &date, &ids)
    })
}

// ---------- 倒计时归零提醒 ----------

/// 等待用户处理的归零提醒，没有则为 `null`
#[cfg(desktop)]
#[tauri::command]
pub async fn get_countdown_reminder() -> Option<desktop::reminder::CountdownReminder> {
    desktop::reminder::pending()
}

/// 处理归零提醒：`pause` 为真时暂停提醒针对的那次计时（已经结束则什么也不做），否则继续学习
#[cfg(desktop)]
#[tauri::command]
pub async fn answer_countdown_reminder<R: Runtime>(
    app: AppHandle<R>,
    session_id: i64,
    pause: bool,
) -> AppResult<()> {
    desktop::reminder::answer(&app, session_id, pause)
}

// ---------- 离开时自动暂停 ----------

/// 等待处理的离开（已经回来的），没有则为 `null`
#[cfg(desktop)]
#[tauri::command]
pub async fn get_away() -> Option<desktop::away::Away> {
    desktop::away::pending()
}

/// 处理离开卡片（用离开的时刻认出是哪一次）：`keep` 为真时保留离开的时间、接着原来的计时，
/// 否则不算这段，按设置从现在开始计时或保持暂停
#[cfg(desktop)]
#[tauri::command]
pub async fn answer_away<R: Runtime>(app: AppHandle<R>, left_at: i64, keep: bool) -> AppResult<()> {
    desktop::away::answer(&app, left_at, keep)
}

// ---------- 开机自启 ----------

/// 系统里是否已登记开机自启
#[cfg(desktop)]
#[tauri::command]
pub async fn get_autostart<R: Runtime>(app: AppHandle<R>) -> AppResult<bool> {
    desktop::startup::autostart_enabled(&app)
}

/// 打开或关闭开机自启，返回系统里的实际状态
#[cfg(desktop)]
#[tauri::command]
pub async fn set_autostart<R: Runtime>(app: AppHandle<R>, enabled: bool) -> AppResult<bool> {
    desktop::startup::set_autostart(&app, enabled)
}

// ---------- 悬浮窗 ----------

/// 进入悬浮窗：打开悬浮窗、收起主窗口（主窗口顶栏的按钮）
#[cfg(desktop)]
#[tauri::command]
pub async fn enter_float<R: Runtime>(app: AppHandle<R>) {
    float::enter(&app);
}

/// 悬浮窗开着没有（主窗口顶栏的按钮先查一次，之后跟着 `float-open` 事件）
#[cfg(desktop)]
#[tauri::command]
pub async fn float_is_open<R: Runtime>(app: AppHandle<R>) -> bool {
    float::is_open(&app)
}

/// 悬浮窗页面加载好了，后端开始推内容（`float-view` 事件）
#[cfg(desktop)]
#[tauri::command]
pub async fn float_ready<R: Runtime>(app: AppHandle<R>) {
    float::ready(&app);
}

/// 悬浮窗页面量好了展开时多大，据此摆窗口
#[cfg(desktop)]
#[tauri::command]
pub fn fit_float<R: Runtime>(app: AppHandle<R>, size: float::Size) {
    float::fit(&app, size);
}

/// 在悬浮窗上按下左键、按着移动、松手。不用异步命令：异步的先后不保证
#[cfg(desktop)]
#[tauri::command]
pub fn press_float<R: Runtime>(app: AppHandle<R>, part: float::Part, at: float::Point) {
    float::press(&app, part, at);
}

#[cfg(desktop)]
#[tauri::command]
pub fn drag_float<R: Runtime>(app: AppHandle<R>) {
    float::drag(&app);
}

#[cfg(desktop)]
#[tauri::command]
pub fn release_float<R: Runtime>(app: AppHandle<R>, part: float::Part) {
    float::release(&app, part);
}

/// v0.3.8 以前存在网页里的悬浮窗位置，交给后端保管
#[cfg(desktop)]
#[tauri::command]
pub async fn import_float_placement<R: Runtime>(
    app: AppHandle<R>,
    placement: float::Placement,
) -> AppResult<()> {
    float::import_placement(&app, placement)
}

/// 用读屏软件等点了悬浮窗上的开始 / 暂停（鼠标点的由按下和松手判断）
#[cfg(desktop)]
#[tauri::command]
pub async fn toggle_float_timer<R: Runtime>(app: AppHandle<R>) {
    float::toggle_timer(&app);
}

/// 悬浮窗的右键菜单
#[cfg(desktop)]
#[tauri::command]
pub async fn show_float_menu<R: Runtime>(app: AppHandle<R>) -> AppResult<()> {
    float::show_menu(&app)
}

/// 悬浮窗加大、减小 `by`（百分比）
#[cfg(desktop)]
#[tauri::command]
pub async fn zoom_float<R: Runtime>(app: AppHandle<R>, by: i64) {
    float::zoom(&app, by);
}

/// 悬浮窗点击穿透：鼠标在形状外面时打开，点击落到下面的软件
#[cfg(desktop)]
#[tauri::command]
pub async fn set_float_passthrough<R: Runtime>(app: AppHandle<R>, on: bool) {
    float::set_passthrough(&app, on);
}

/// 回到主窗口（双击悬浮窗、右键「打开 Learnis」），悬浮窗照旧开着
#[cfg(desktop)]
#[tauri::command]
pub async fn open_main_window<R: Runtime>(app: AppHandle<R>) {
    desktop::main_window::show(&app);
}

/// 主窗口页面第一次画好了，可以显示出来
#[cfg(desktop)]
#[tauri::command]
pub async fn main_window_ready<R: Runtime>(app: AppHandle<R>) {
    desktop::main_window::painted(&app);
}

/// 主窗口收起后页面的回答：忙着就是 `null`，不忙就交出停在哪，可以销毁了
#[cfg(desktop)]
#[tauri::command]
pub async fn leave_main_window<R: Runtime>(
    app: AppHandle<R>,
    page: Option<desktop::main_window::Page>,
) {
    desktop::main_window::answered(&app, page);
}

/// 按设置给主窗口开系统材质，返回是否开成了；没开成页面用实色底
#[cfg(desktop)]
#[tauri::command]
pub async fn sync_window_material<R: Runtime>(app: AppHandle<R>) -> bool {
    desktop::material::sync(&app)
}

// ---------- 关于与更新 ----------

/// 项目地址，取自 `Cargo.toml` 的 `repository`
const PROJECT_URL: &str = env!("CARGO_PKG_REPOSITORY");

/// 用系统默认浏览器打开项目地址。地址写死在后端，前端不能借此打开任意链接。
#[tauri::command]
pub async fn open_project_page() -> AppResult<()> {
    open::that_detached(PROJECT_URL)
        .map_err(|err| AppError::Internal(format!("无法打开浏览器：{err}")))
}

/// 检查新版本，已是最新时返回 `null`
#[cfg(desktop)]
#[tauri::command]
pub async fn check_update<R: Runtime>(
    app: AppHandle<R>,
) -> AppResult<Option<desktop::updater::UpdateInfo>> {
    desktop::updater::check(&app).await
}

/// 下载并安装新版本，完成后自动重启；下载进度通过 `update-progress` 事件发出
#[cfg(desktop)]
#[tauri::command]
pub async fn install_update<R: Runtime>(app: AppHandle<R>) -> AppResult<()> {
    desktop::updater::install(&app).await
}

#[cfg(test)]
mod tests {
    use super::PROJECT_URL;

    #[test]
    fn project_url_points_to_github_repository() {
        assert_eq!(PROJECT_URL, "https://github.com/pinchuan54/Learnis");
    }
}

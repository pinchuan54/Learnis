//! 离开电脑时自动暂停（#81）。
//!
//! - 计时中键鼠超过设定的分钟数没动（锁屏时 1 分钟）就算离开：计时停在最后一次操作的时刻，
//!   离开的时间在用户确认前不算学习；
//! - 睡眠、关机、退出程序留下的断档（计时心跳，#55）也算离开；
//! - 回来（再动键鼠）时弹出卡片，窗口不在前台时同时发带按钮的系统通知：【保留】接上原来的计时，
//!   离开的时间照算；【扣除】不算，按设置从现在开始新的计时，或者保持暂停。
//!   不处理就保持暂停；直接开始计时当作扣除。

use std::sync::Mutex;

use chrono::Utc;
use rusqlite::Connection;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, Runtime};

use super::emit_timer_changed;
use super::watcher::{format_minutes, format_moment};
use crate::db::Db;
use crate::domain::model::Session;
use crate::domain::{Ctx, sessions, settings};
use crate::error::AppResult;
use crate::platform;

/// 离开卡片出现或被处理后通知前端刷新
pub const AWAY_EVENT: &str = "away";

const MINUTE_MS: i64 = 60_000;
/// 判定离开后，比离开时刻晚这么多的操作才算回来（两个时钟的读数有毫秒级误差）
const BACK_MARGIN_MS: i64 = 2_000;

const ACTION_KEEP: &str = "keep";
const ACTION_DEDUCT: &str = "deduct";

/// 一次离开
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Away {
    /// 停在离开处的那次计时
    pub session_id: i64,
    pub plan_id: i64,
    /// 离开的时刻（计时停在这里）
    pub left_at: i64,
    /// 回来的时刻；还没回来时为 `None`，不显示卡片
    pub back_at: Option<i64>,
    /// 键鼠没动判定的离开；睡眠、关机、退出程序为 `false`
    pub idle: bool,
}

static PENDING: Mutex<Option<Away>> = Mutex::new(None);

/// 一次检查后要做的事
#[derive(Debug, PartialEq, Eq)]
enum Step {
    None,
    /// 判定离开，计时停在这个时刻
    Leave(i64),
    /// 回来了，回来的时刻
    Back(i64),
}

/// 根据计时和键鼠状态决定要做什么。`locked` 只在键鼠 1 分钟以上没动时才读。
fn observe(
    pending: Option<&Away>,
    running: bool,
    limit_ms: Option<i64>,
    now: i64,
    last_input: i64,
    locked: impl FnOnce() -> bool,
) -> Step {
    match pending {
        Some(away) if away.back_at.is_none() && last_input > away.left_at + BACK_MARGIN_MS => {
            Step::Back(last_input)
        }
        None if running => {
            let idle = now - last_input;
            let away =
                limit_ms.is_some_and(|limit| idle >= limit || (idle >= MINUTE_MS && locked()));
            if away {
                Step::Leave(last_input)
            } else {
                Step::None
            }
        }
        _ => Step::None,
    }
}

/// 等待处理的离开（已经回来的才算），没有则为 `None`
pub fn pending() -> Option<Away> {
    PENDING
        .lock()
        .ok()
        .and_then(|guard| guard.clone())
        .filter(|away| away.back_at.is_some())
}

/// 按条件取走等待中的离开
fn take_if(condition: impl FnOnce(&Away) -> bool) -> Option<Away> {
    let mut guard = PENDING.lock().ok()?;
    guard.take_if(|away| condition(away))
}

fn set_pending(away: Away) {
    if let Ok(mut guard) = PENDING.lock() {
        *guard = Some(away);
    }
}

/// 每秒检查一次（计时监视线程里）：判定离开、回来
pub fn check<R: Runtime>(app: &AppHandle<R>) {
    let Some(db) = app.try_state::<Db>() else {
        return;
    };
    let Ok((settings, running)) =
        db.with(|conn| Ok((settings::get(conn)?, sessions::running(conn)?.is_some())))
    else {
        return;
    };
    // 计时在走时还有离开卡片，说明用户直接开始了计时：当作扣除，收起卡片
    if running && take_if(|_| true).is_some() {
        let _ = app.emit(AWAY_EVENT, ());
    }
    let now = Utc::now().timestamp_millis();
    let Some(last_input) = platform::last_input_at(now) else {
        return;
    };
    let pending = PENDING.lock().ok().and_then(|guard| guard.clone());
    let limit_ms = settings
        .away_pause
        .then_some(settings.away_minutes * MINUTE_MS);
    match observe(
        pending.as_ref(),
        running,
        limit_ms,
        now,
        last_input,
        platform::locked,
    ) {
        Step::None => {}
        Step::Leave(at) => {
            let stopped = db.with(|conn| sessions::stop_at(conn, &Ctx::load(conn)?, at));
            match stopped {
                Ok(Some(session)) => left(app, &session, None, true),
                Ok(None) => emit_timer_changed(app),
                Err(err) => eprintln!("离开时暂停计时失败：{err}"),
            }
        }
        Step::Back(at) => {
            if let Some(mut away) = pending {
                away.back_at = Some(at);
                set_pending(away.clone());
                show(app, &away);
            }
        }
    }
}

/// 睡眠、关机、退出程序回来，计时心跳发现断档、计时已停下：直接弹出卡片
pub fn offline<R: Runtime>(app: &AppHandle<R>, session: &Session) {
    left(app, session, Some(Utc::now().timestamp_millis()), false);
}

/// 计时停在了离开处：记下这次离开，已经回来就弹出卡片
fn left<R: Runtime>(app: &AppHandle<R>, session: &Session, back_at: Option<i64>, idle: bool) {
    let away = Away {
        session_id: session.id,
        plan_id: session.plan_id,
        left_at: session.end_at.unwrap_or(session.start_at),
        back_at,
        idle,
    };
    set_pending(away.clone());
    emit_timer_changed(app);
    if back_at.is_some() {
        show(app, &away);
    }
}

/// 界面里弹出卡片；窗口不在前台时再发带按钮的系统通知
fn show<R: Runtime>(app: &AppHandle<R>, away: &Away) {
    let _ = app.emit(AWAY_EVENT, ());
    let Some(back_at) = away.back_at else {
        return;
    };
    let loaded = app
        .state::<Db>()
        .with(|conn| Ok((Ctx::load(conn)?, settings::get(conn)?)));
    let Ok((ctx, settings)) = loaded else {
        return;
    };
    let title = format!(
        "你离开了 {}",
        format_minutes((back_at - away.left_at) / MINUTE_MS)
    );
    let left = format_moment(away.left_at, &ctx);
    let body = format!(
        "{left}–{}，计时已在 {left} 暂停，要保留这段时间的计时吗？",
        format_moment(back_at, &ctx),
    );
    // 和离开卡片（AwayCard.tsx）的按钮一致
    let deduct = if settings.away_continue {
        "扣除"
    } else {
        "扣除并暂停"
    };
    let left_at = away.left_at;
    super::alert(
        app,
        &title,
        &body,
        &[(ACTION_KEEP, "保留"), (ACTION_DEDUCT, deduct)],
        // 关掉通知不算选择，卡片留着，计时保持暂停
        move |app, action| {
            let Some(action) = action else {
                return;
            };
            if let Err(err) = answer(app, left_at, action == ACTION_KEEP) {
                super::notify(app, "无法保留离开的时间", &err.to_string());
            }
        },
    );
}

/// 用户处理离开卡片：保留或扣除，见 [`settle`]。
/// 用离开的时刻认出是哪一次离开（保留后同一次计时还可能再离开）；已经处理过
/// （例如在界面和通知里各点了一次，或是点了旧通知）就什么也不做。
pub fn answer<R: Runtime>(app: &AppHandle<R>, left_at: i64, keep: bool) -> AppResult<()> {
    let Some(away) = take_if(|away| away.left_at == left_at) else {
        return Ok(());
    };
    let _ = app.emit(AWAY_EVENT, ());
    let result = app
        .state::<Db>()
        .with(|conn| settle(conn, &Ctx::load(conn)?, &away, keep));
    emit_timer_changed(app);
    result
}

/// `keep` 为真时接上原来的计时（离开的时间照算）；否则不算这段，按设置从现在开始新的计时，或者保持暂停
fn settle(conn: &Connection, ctx: &Ctx, away: &Away, keep: bool) -> AppResult<()> {
    if keep {
        sessions::resume(conn, ctx, away.session_id)?;
    } else if settings::get(conn)?.away_continue && sessions::running(conn)?.is_none() {
        sessions::start(conn, ctx, away.plan_id)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::domain::plans::{create, sample_input};
    use crate::domain::testing::{conn, ctx_at, d, ms_at};

    const LIMIT: Option<i64> = Some(10 * MINUTE_MS);
    /// 10:10，最后一次动键鼠
    const LEFT: i64 = 1_000 * MINUTE_MS;

    fn unlocked() -> bool {
        false
    }

    fn away(back_at: Option<i64>) -> Away {
        Away {
            session_id: 1,
            plan_id: 1,
            left_at: LEFT,
            back_at,
            idle: true,
        }
    }

    #[test]
    fn leaves_after_limit_and_goes_back_to_last_input() {
        let at = |minutes: i64| {
            observe(
                None,
                true,
                LIMIT,
                LEFT + minutes * MINUTE_MS,
                LEFT,
                unlocked,
            )
        };
        assert_eq!(at(9), Step::None);
        // 10:20 判定离开，计时停在 10:10
        assert_eq!(at(10), Step::Leave(LEFT));
    }

    #[test]
    fn does_nothing_when_switched_off_or_not_timing() {
        let now = LEFT + 30 * MINUTE_MS;
        assert_eq!(observe(None, true, None, now, LEFT, || true), Step::None);
        assert_eq!(observe(None, false, LIMIT, now, LEFT, || true), Step::None);
    }

    #[test]
    fn locked_for_a_minute_counts_as_leaving() {
        let at = |seconds: i64| observe(None, true, LIMIT, LEFT + seconds * 1000, LEFT, || true);
        assert_eq!(at(59), Step::None);
        assert_eq!(at(60), Step::Leave(LEFT));
    }

    #[test]
    fn lock_state_is_only_read_after_a_minute_idle() {
        let step = observe(None, true, LIMIT, LEFT + 30_000, LEFT, || {
            panic!("不该读锁屏状态")
        });
        assert_eq!(step, Step::None);
    }

    #[test]
    fn comes_back_on_new_input() {
        let waiting = away(None);
        let now = LEFT + 28 * MINUTE_MS;
        // 还是离开时那次操作（读数误差内）：没回来
        assert_eq!(
            observe(Some(&waiting), false, LIMIT, now, LEFT + 500, unlocked),
            Step::None
        );
        assert_eq!(
            observe(Some(&waiting), false, LIMIT, now, now, unlocked),
            Step::Back(now)
        );
    }

    #[test]
    fn waits_for_answer_once_back() {
        let back = away(Some(LEFT + 28 * MINUTE_MS));
        let now = LEFT + 40 * MINUTE_MS;
        assert_eq!(
            observe(Some(&back), false, LIMIT, now, now, unlocked),
            Step::None
        );
    }

    /// 2 日 9 点开始计时，10 点离开；`goes_on` 是设置里的「扣除后接着计时」
    fn left_at_ten(goes_on: bool) -> (Connection, Away) {
        let mut conn = conn();
        let input = sample_input(600, "2026-11-01", "2026-11-30");
        let plan = create(&mut conn, &ctx_at("2026-11-01", 0), &input).unwrap();
        settings::update(&conn, &json!({ "awayContinue": goes_on })).unwrap();
        let session = sessions::start(&conn, &ctx_at("2026-11-02", 9), plan.id).unwrap();
        let left_at = ms_at("2026-11-02", 10);
        sessions::stop_at(&conn, &ctx_at("2026-11-02", 11), left_at).unwrap();
        let away = Away {
            session_id: session.id,
            plan_id: plan.id,
            left_at,
            ..away(Some(ms_at("2026-11-02", 11)))
        };
        (conn, away)
    }

    /// 每条记录的起止
    fn records(conn: &Connection) -> Vec<(i64, Option<i64>)> {
        sessions::list_overlapping(conn, 0, i64::MAX, i64::MAX)
            .unwrap()
            .iter()
            .map(|session| (session.start_at, session.end_at))
            .collect()
    }

    #[test]
    fn deduct_starts_a_new_timer_from_now() {
        let (conn, away) = left_at_ten(true);
        settle(&conn, &ctx_at("2026-11-02", 11), &away, false).unwrap();
        let before = (ms_at("2026-11-02", 9), Some(away.left_at));
        assert_eq!(records(&conn), [before, (ms_at("2026-11-02", 11), None)]);
    }

    #[test]
    fn deduct_stays_paused_when_switched_off() {
        let (conn, away) = left_at_ten(false);
        // 隔天才回来：昨天的不变，今天从 0 开始
        let ctx = ctx_at("2026-11-03", 8);
        settle(&conn, &ctx, &away, false).unwrap();
        assert_eq!(
            records(&conn),
            [(ms_at("2026-11-02", 9), Some(away.left_at))]
        );
        let studied =
            sessions::studied_by_plan_day(&conn, &ctx, d("2026-11-02"), d("2026-11-03")).unwrap();
        assert_eq!(studied.get(&(away.plan_id, d("2026-11-02"))), Some(&3600));
        assert_eq!(studied.get(&(away.plan_id, d("2026-11-03"))), None);
    }

    #[test]
    fn keep_goes_on_with_the_same_timer_either_way() {
        for goes_on in [true, false] {
            let (conn, away) = left_at_ten(goes_on);
            settle(&conn, &ctx_at("2026-11-02", 11), &away, true).unwrap();
            assert_eq!(records(&conn), [(ms_at("2026-11-02", 9), None)]);
        }
    }

    #[test]
    fn deduct_leaves_a_running_timer_alone() {
        for goes_on in [true, false] {
            let (conn, away) = left_at_ten(goes_on);
            sessions::start(&conn, &ctx_at("2026-11-02", 11), away.plan_id).unwrap();
            let before = records(&conn);
            settle(&conn, &ctx_at("2026-11-02", 12), &away, false).unwrap();
            assert_eq!(records(&conn), before);
        }
    }
}

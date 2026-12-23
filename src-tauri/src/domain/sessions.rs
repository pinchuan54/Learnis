//! 学习记录：计时器开始 / 暂停、手动补录与学习时长统计。
//!
//! 计时只记录开始和结束时间戳；正在进行的计时 `end_at` 为空，并由计时监视定期记心跳。
//! 程序崩溃、安装更新后很快重开，计时接着走；关机、睡眠这类长时间断档，
//! 计时停在断档开始处（见 [`keep_alive`]）。拖着调时间时不断开，只记下按住了多久（见 [`hold`]）。

use std::collections::HashMap;

use chrono::NaiveDate;
use rusqlite::{Connection, OptionalExtension, Row, params};

use super::Ctx;
use super::model::{Session, SessionInput, SessionSource};
use super::{corrections, plans};
use crate::error::{AppError, AppResult};
use crate::time::{date_of, day_start_ms, next_day, split_by_day};

/// 短于 1 秒的计时视为误触，暂停时直接丢弃
const MIN_SESSION_MS: i64 = 1000;
const MAX_NOTE_CHARS: usize = 200;
/// 计时进行中，每隔这么久记一次心跳
const HEARTBEAT_MS: i64 = 10_000;
/// 心跳断开超过这么久，说明期间关机、睡眠或程序没在运行
const STALE_MS: i64 = 2 * 60_000;

const SELECT_SESSION: &str =
    "SELECT id, plan_id, start_at, end_at, held_ms, source, note FROM sessions";

fn map_session(row: &Row) -> rusqlite::Result<Session> {
    Ok(Session {
        id: row.get(0)?,
        plan_id: row.get(1)?,
        start_at: row.get(2)?,
        end_at: row.get(3)?,
        held_ms: row.get(4)?,
        source: SessionSource::parse(&row.get::<_, String>(5)?),
        note: row.get(6)?,
    })
}

pub fn get(conn: &Connection, id: i64) -> AppResult<Session> {
    conn.query_row(
        &format!("{SELECT_SESSION} WHERE id = ?1"),
        [id],
        map_session,
    )
    .optional()?
    .ok_or(AppError::NotFound("该学习记录"))
}

/// 正在进行的计时
pub fn running(conn: &Connection) -> AppResult<Option<Session>> {
    Ok(conn
        .query_row(
            &format!("{SELECT_SESSION} WHERE end_at IS NULL"),
            [],
            map_session,
        )
        .optional()?)
}

pub fn start(conn: &Connection, ctx: &Ctx, plan_id: i64) -> AppResult<Session> {
    let plan = plans::get(conn, plan_id)?;
    if plan.archived {
        return Err(AppError::invalid("计划已归档，不能计时"));
    }
    if running(conn)?.is_some() {
        return Err(AppError::conflict("已经有一个计时正在进行"));
    }
    conn.execute(
        "INSERT INTO sessions (plan_id, start_at, alive_at, source, created_at, updated_at)
         VALUES (?1, ?2, ?2, ?3, ?2, ?2)",
        params![plan_id, ctx.now_ms, SessionSource::Timer.as_str()],
    )?;
    get(conn, conn.last_insert_rowid())
}

/// 暂停正在进行的计时；没有计时或计时不足 1 秒时返回 `None`
pub fn stop(conn: &Connection, ctx: &Ctx) -> AppResult<Option<Session>> {
    let Some(session) = running(conn)? else {
        return Ok(None);
    };
    if ctx.now_ms - session.start_at - session.held_ms < MIN_SESSION_MS {
        conn.execute("DELETE FROM sessions WHERE id = ?1", [session.id])?;
        return Ok(None);
    }
    conn.execute(
        "UPDATE sessions SET end_at = ?1, updated_at = ?1 WHERE id = ?2",
        params![ctx.now_ms, session.id],
    )?;
    get(conn, session.id).map(Some)
}

/// 只在指定的那次计时仍在进行时暂停它，返回是否暂停了。
/// 用于响应较早发出的提醒：期间用户可能已经暂停或换了计划，这时什么也不做。
pub fn stop_if_running(conn: &Connection, ctx: &Ctx, session_id: i64) -> AppResult<bool> {
    match running(conn)? {
        Some(session) if session.id == session_id => {
            stop(conn, ctx)?;
            Ok(true)
        }
        _ => Ok(false),
    }
}

/// 把正在进行的计时停在较早的时刻 `at`（离开电脑、断档开始的时候），不早于计时开始；
/// 返回停下的计时，没有计时或不足 1 秒时为 `None`
pub fn stop_at(conn: &Connection, ctx: &Ctx, at: i64) -> AppResult<Option<Session>> {
    let Some(session) = running(conn)? else {
        return Ok(None);
    };
    stop(
        conn,
        &Ctx::new(at.clamp(session.start_at, ctx.now_ms), ctx.tz),
    )
}

/// 保留离开的时间：把停在离开处的那次计时重新接上，从开始一直算到现在，接着计时。
/// 之后有了别的记录（开始了新的计时、补录了离开期间的时间）就不能接上。
pub fn resume(conn: &Connection, ctx: &Ctx, id: i64) -> AppResult<Session> {
    let session = get(conn, id)?;
    let Some(end_at) = session.end_at else {
        return Ok(session);
    };
    if plans::get(conn, session.plan_id)?.archived {
        return Err(AppError::invalid("计划已归档，不能计时"));
    }
    let later: Option<i64> = conn
        .query_row(
            "SELECT id FROM sessions WHERE id != ?1 AND COALESCE(end_at, ?2) > ?3 LIMIT 1",
            params![id, ctx.now_ms, end_at],
            |row| row.get(0),
        )
        .optional()?;
    if later.is_some() {
        return Err(AppError::conflict(
            "之后已有别的学习记录，不能保留离开的时间",
        ));
    }
    conn.execute(
        "UPDATE sessions SET end_at = NULL, alive_at = ?1, updated_at = ?1 WHERE id = ?2",
        params![ctx.now_ms, id],
    )?;
    get(conn, id)
}

/// 拖着调时间按住了 `held_ms`，刚松手：记在这个计划正在进行的计时上，不算学习。撤销时是负数，还回去。
/// 按住时计时可能已经在别处停了，那就什么也不做。
///
/// 按住的时间都记在计时开始的那一天。昨天开始的计时在这里切开，按住的那段留在两条之间；
/// 撤销时再接回一条。
pub fn hold(conn: &Connection, ctx: &Ctx, plan_id: i64, held_ms: i64) -> AppResult<()> {
    let Some(session) = running(conn)?.filter(|session| session.plan_id == plan_id) else {
        return Ok(());
    };
    if held_ms > 0 && date_of(session.start_at, ctx.tz) < ctx.today {
        stop_at(conn, ctx, ctx.now_ms - held_ms)?;
        start(conn, ctx, plan_id)?;
        return Ok(());
    }
    let held = session.held_ms + held_ms;
    if held < 0 {
        let cut: Option<i64> = conn
            .query_row(
                "SELECT id FROM sessions WHERE plan_id = ?1 AND end_at = ?2",
                [plan_id, session.start_at + held],
                |row| row.get(0),
            )
            .optional()?;
        if let Some(id) = cut {
            delete(conn, session.id)?;
            resume(conn, ctx, id)?;
            return Ok(());
        }
    }
    let longest = (ctx.now_ms - session.start_at).max(0);
    // 顺便记心跳：之后断档时停下的时刻不会早于按住的这段
    conn.execute(
        "UPDATE sessions SET held_ms = ?1, alive_at = ?2, updated_at = ?2 WHERE id = ?3",
        params![held.clamp(0, longest), ctx.now_ms, session.id],
    )?;
    Ok(())
}

/// 计时心跳，由计时监视每秒调用：给正在进行的计时记下「还在走」的时刻。
/// 心跳断开太久时，把计时停在最后一次心跳处，返回停下的计时。
pub fn keep_alive(conn: &Connection, ctx: &Ctx) -> AppResult<Option<Session>> {
    let alive_at: Option<Option<i64>> = conn
        .query_row(
            "SELECT alive_at FROM sessions WHERE end_at IS NULL",
            [],
            |row| row.get(0),
        )
        .optional()?;
    match alive_at {
        None => Ok(None),
        Some(Some(at)) if ctx.now_ms - at > STALE_MS => stop_at(conn, ctx, at),
        Some(Some(at)) if ctx.now_ms - at < HEARTBEAT_MS => Ok(None),
        // 该记心跳了，或是旧版本开始的计时（还没有心跳，从现在开始记）
        Some(_) => {
            conn.execute(
                "UPDATE sessions SET alive_at = ?1 WHERE end_at IS NULL",
                [ctx.now_ms],
            )?;
            Ok(None)
        }
    }
}

fn validate_input(
    conn: &Connection,
    ctx: &Ctx,
    input: &SessionInput,
    exclude_id: Option<i64>,
) -> AppResult<()> {
    plans::get(conn, input.plan_id)?;
    if input.end_at <= input.start_at {
        return Err(AppError::invalid("结束时间必须晚于开始时间"));
    }
    if input.end_at > ctx.now_ms {
        return Err(AppError::invalid("不能记录未来的时间"));
    }
    if input.note.chars().count() > MAX_NOTE_CHARS {
        return Err(AppError::invalid(format!(
            "备注不能超过 {MAX_NOTE_CHARS} 个字"
        )));
    }
    // 同一时间只能在学一件事：不能与其他记录（含正在进行的计时）重叠
    let overlapping: Option<i64> = conn
        .query_row(
            "SELECT id FROM sessions
             WHERE id != ?1 AND start_at < ?2 AND COALESCE(end_at, ?3) > ?4
             LIMIT 1",
            params![
                exclude_id.unwrap_or(-1),
                input.end_at,
                ctx.now_ms,
                input.start_at
            ],
            |row| row.get(0),
        )
        .optional()?;
    if overlapping.is_some() {
        return Err(AppError::conflict("与已有的学习记录时间重叠"));
    }
    Ok(())
}

/// 手动补录
pub fn add_manual(conn: &Connection, ctx: &Ctx, input: &SessionInput) -> AppResult<Session> {
    validate_input(conn, ctx, input, None)?;
    conn.execute(
        "INSERT INTO sessions (plan_id, start_at, end_at, source, note, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)",
        params![
            input.plan_id,
            input.start_at,
            input.end_at,
            SessionSource::Manual.as_str(),
            input.note.trim(),
            ctx.now_ms
        ],
    )?;
    get(conn, conn.last_insert_rowid())
}

/// 修改已结束的记录（计时器或补录产生的都可以）。改了时间就以填的为准，不再扣按住的时间
pub fn update(conn: &Connection, ctx: &Ctx, id: i64, input: &SessionInput) -> AppResult<Session> {
    let session = get(conn, id)?;
    if session.end_at.is_none() {
        return Err(AppError::conflict("正在计时的记录不能修改，请先暂停"));
    }
    validate_input(conn, ctx, input, Some(id))?;
    let moved = (input.start_at, Some(input.end_at)) != (session.start_at, session.end_at);
    let held_ms = if moved { 0 } else { session.held_ms };
    conn.execute(
        "UPDATE sessions SET plan_id = ?1, start_at = ?2, end_at = ?3, held_ms = ?4, note = ?5,
                updated_at = ?6
         WHERE id = ?7",
        params![
            input.plan_id,
            input.start_at,
            input.end_at,
            held_ms,
            input.note.trim(),
            ctx.now_ms,
            id
        ],
    )?;
    get(conn, id)
}

/// 删除记录；删除正在进行的计时等于取消本次计时
pub fn delete(conn: &Connection, id: i64) -> AppResult<()> {
    let changed = conn.execute("DELETE FROM sessions WHERE id = ?1", [id])?;
    if changed == 0 {
        return Err(AppError::NotFound("该学习记录"));
    }
    Ok(())
}

/// 与时间段 `[from, to)` 有交集的记录，按开始时间排序
pub fn list_overlapping(
    conn: &Connection,
    from_ms: i64,
    to_ms: i64,
    now_ms: i64,
) -> AppResult<Vec<Session>> {
    let mut stmt = conn.prepare(&format!(
        "{SELECT_SESSION} WHERE start_at < ?2 AND COALESCE(end_at, ?3) > ?1 ORDER BY start_at"
    ))?;
    let sessions = stmt
        .query_map(params![from_ms, to_ms, now_ms], map_session)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(sessions)
}

/// 统计 `[from, to]` 日期范围内，各计划每天的学习秒数，见 [`studied_ms_by_plan_day`]
pub fn studied_by_plan_day(
    conn: &Connection,
    ctx: &Ctx,
    from: NaiveDate,
    to: NaiveDate,
) -> AppResult<HashMap<(i64, NaiveDate), i64>> {
    let mut totals = studied_ms_by_plan_day(conn, ctx, from, to)?;
    for value in totals.values_mut() {
        *value /= 1000;
    }
    Ok(totals)
}

/// 统计 `[from, to]` 日期范围内，各计划每天学了多少毫秒：学习记录加上手动修正。
/// 跨日界线的记录按日界线切开分别计入；正在进行的计时算到当前时刻。按住的时间从开始那天扣。
/// 修正后小于 0 的（例如扣过时间后又删了学习记录）按 0 计。
pub fn studied_ms_by_plan_day(
    conn: &Connection,
    ctx: &Ctx,
    from: NaiveDate,
    to: NaiveDate,
) -> AppResult<HashMap<(i64, NaiveDate), i64>> {
    let range_start = day_start_ms(from, ctx.tz);
    let range_end = day_start_ms(next_day(to), ctx.tz);
    let mut totals: HashMap<(i64, NaiveDate), i64> = HashMap::new();
    for session in list_overlapping(conn, range_start, range_end, ctx.now_ms)? {
        let start = session.start_at.max(range_start);
        let end = session.end_at.unwrap_or(ctx.now_ms).min(range_end);
        if end <= start {
            continue;
        }
        for (date, ms) in split_by_day(start, end, ctx.tz) {
            *totals.entry((session.plan_id, date)).or_default() += ms;
        }
        if session.start_at >= range_start {
            let date = date_of(session.start_at, ctx.tz);
            *totals.entry((session.plan_id, date)).or_default() -= session.held_ms;
        }
    }
    for (key, seconds) in corrections::by_plan_day(conn, from, to)? {
        *totals.entry(key).or_default() += seconds * 1000;
    }
    for value in totals.values_mut() {
        *value = (*value).max(0);
    }
    Ok(totals)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::plans::{create, sample_input};
    use crate::domain::testing::{HOUR_MS, conn, ctx_at, d, ms_at};

    fn setup() -> (Connection, i64) {
        let mut conn = conn();
        let plan = create(
            &mut conn,
            &ctx_at("2026-11-01", 0),
            &sample_input(600, "2026-11-01", "2026-11-30"),
        )
        .unwrap();
        (conn, plan.id)
    }

    #[test]
    fn start_and_stop_timer() {
        let (conn, plan_id) = setup();
        let started = start(&conn, &ctx_at("2026-11-02", 9), plan_id).unwrap();
        assert!(started.end_at.is_none());
        assert!(start(&conn, &ctx_at("2026-11-02", 9), plan_id).is_err());

        let stopped = stop(&conn, &ctx_at("2026-11-02", 10)).unwrap().unwrap();
        assert_eq!(stopped.end_at, Some(ms_at("2026-11-02", 10)));
        assert!(running(&conn).unwrap().is_none());
        assert!(stop(&conn, &ctx_at("2026-11-02", 11)).unwrap().is_none());
    }

    #[test]
    fn stop_if_running_only_stops_that_session() {
        let (conn, plan_id) = setup();
        let first = start(&conn, &ctx_at("2026-11-02", 9), plan_id).unwrap();
        stop(&conn, &ctx_at("2026-11-02", 10)).unwrap();
        let second = start(&conn, &ctx_at("2026-11-02", 11), plan_id).unwrap();

        // 旧计时的提醒不能暂停新的计时
        assert!(!stop_if_running(&conn, &ctx_at("2026-11-02", 12), first.id).unwrap());
        assert_eq!(running(&conn).unwrap().unwrap().id, second.id);

        assert!(stop_if_running(&conn, &ctx_at("2026-11-02", 12), second.id).unwrap());
        assert!(running(&conn).unwrap().is_none());
        assert!(!stop_if_running(&conn, &ctx_at("2026-11-02", 13), second.id).unwrap());
    }

    fn alive_at(conn: &Connection) -> Option<i64> {
        conn.query_row(
            "SELECT alive_at FROM sessions ORDER BY id DESC LIMIT 1",
            [],
            |row| row.get(0),
        )
        .unwrap()
    }

    #[test]
    fn heartbeat_keeps_timer_running_through_short_gaps() {
        let (conn, plan_id) = setup();
        let ctx = ctx_at("2026-11-02", 9);
        let start_at = ctx.now_ms;
        start(&conn, &ctx, plan_id).unwrap();
        let beat = |ms: i64| keep_alive(&conn, &Ctx::new(ms, ctx.tz)).unwrap();

        // 每秒检查，每 10 秒记一次心跳
        assert_eq!(beat(start_at + 9_000), None);
        assert_eq!(alive_at(&conn), Some(start_at));
        assert_eq!(beat(start_at + 10_000), None);
        assert_eq!(alive_at(&conn), Some(start_at + 10_000));

        // 崩溃、更新后 2 分钟内重开：计时接着走
        assert_eq!(beat(start_at + 130_000), None);
        assert_eq!(alive_at(&conn), Some(start_at + 130_000));
        assert!(running(&conn).unwrap().is_some());
    }

    #[test]
    fn long_gap_stops_timer_at_last_heartbeat() {
        let (conn, plan_id) = setup();
        let ctx = ctx_at("2026-11-02", 9);
        start(&conn, &ctx, plan_id).unwrap();
        let last = ctx.now_ms + HOUR_MS / 2;
        for ms in (ctx.now_ms..=last).step_by(1000) {
            assert_eq!(keep_alive(&conn, &Ctx::new(ms, ctx.tz)).unwrap(), None);
        }

        // 关机 10 小时后重开：计时停在关机前最后一次心跳
        let reopened = Ctx::new(last + 10 * HOUR_MS, ctx.tz);
        let stopped = keep_alive(&conn, &reopened).unwrap().unwrap();
        assert_eq!(stopped.end_at, Some(last));
        assert!(running(&conn).unwrap().is_none());
        let studied =
            studied_by_plan_day(&conn, &reopened, d("2026-11-02"), d("2026-11-02")).unwrap();
        assert_eq!(studied[&(plan_id, d("2026-11-02"))], 1800);
        assert_eq!(keep_alive(&conn, &reopened).unwrap(), None);
    }

    #[test]
    fn stop_at_goes_back_to_the_moment_of_leaving() {
        let (conn, plan_id) = setup();
        let ctx = ctx_at("2026-11-02", 10);
        start(&conn, &ctx_at("2026-11-02", 9), plan_id).unwrap();
        let left = ms_at("2026-11-02", 9) + HOUR_MS / 2;
        let stopped = stop_at(&conn, &ctx, left).unwrap().unwrap();
        assert_eq!(stopped.end_at, Some(left));
        assert!(stop_at(&conn, &ctx, left).unwrap().is_none());

        // 离开的时刻早于开始（不会发生，以防万一）：不足 1 秒，当误触丢弃
        start(&conn, &ctx, plan_id).unwrap();
        assert!(stop_at(&conn, &ctx, left).unwrap().is_none());
        assert!(running(&conn).unwrap().is_none());
    }

    #[test]
    fn resume_counts_the_time_away_and_keeps_running() {
        let (conn, plan_id) = setup();
        let session = start(&conn, &ctx_at("2026-11-02", 9), plan_id).unwrap();
        stop_at(&conn, &ctx_at("2026-11-02", 11), ms_at("2026-11-02", 10)).unwrap();

        let back = ctx_at("2026-11-02", 11);
        let resumed = resume(&conn, &back, session.id).unwrap();
        assert_eq!(resumed.end_at, None);
        assert_eq!(alive_at(&conn), Some(back.now_ms));
        let studied = studied_by_plan_day(&conn, &back, d("2026-11-02"), d("2026-11-02")).unwrap();
        assert_eq!(studied[&(plan_id, d("2026-11-02"))], 2 * 3600);
    }

    #[test]
    fn resume_refuses_when_other_records_follow() {
        let (conn, plan_id) = setup();
        let session = start(&conn, &ctx_at("2026-11-02", 9), plan_id).unwrap();
        stop_at(&conn, &ctx_at("2026-11-02", 11), ms_at("2026-11-02", 10)).unwrap();

        // 已经开始了新的计时
        start(&conn, &ctx_at("2026-11-02", 11), plan_id).unwrap();
        let later = ctx_at("2026-11-02", 12);
        assert!(matches!(
            resume(&conn, &later, session.id),
            Err(AppError::Conflict(_))
        ));
        assert_eq!(
            get(&conn, session.id).unwrap().end_at,
            Some(ms_at("2026-11-02", 10))
        );
    }

    fn all(conn: &Connection) -> Vec<Session> {
        list_overlapping(conn, 0, i64::MAX, i64::MAX).unwrap()
    }

    fn studied_ms(conn: &Connection, ctx: &Ctx, plan_id: i64, date: &str) -> i64 {
        studied_ms_by_plan_day(conn, ctx, d(date), d(date))
            .unwrap()
            .get(&(plan_id, d(date)))
            .copied()
            .unwrap_or(0)
    }

    #[test]
    fn holding_many_times_keeps_one_record_and_exact_total() {
        let (conn, plan_id) = setup();
        let ctx = ctx_at("2026-11-02", 9);
        let started = start(&conn, &ctx, plan_id).unwrap();
        // 走 700 毫秒，按住 1234 毫秒，反复 5 次
        let mut now = ctx.now_ms;
        for _ in 0..5 {
            now += 700 + 1234;
            hold(&conn, &Ctx::new(now, ctx.tz), plan_id, 1234).unwrap();
        }
        let end = Ctx::new(now + 700, ctx.tz);
        assert_eq!(studied_ms(&conn, &end, plan_id, "2026-11-02"), 6 * 700);

        stop(&conn, &end).unwrap();
        let [session] = all(&conn).try_into().unwrap();
        assert_eq!(
            (session.id, session.start_at, session.end_at),
            (started.id, ctx.now_ms, Some(end.now_ms))
        );
        assert_eq!(session.held_ms, 5 * 1234);
        assert_eq!(studied_ms(&conn, &end, plan_id, "2026-11-02"), 6 * 700);
    }

    #[test]
    fn timer_from_yesterday_is_cut_once_and_undo_joins_it_again() {
        let (conn, plan_id) = setup();
        let yesterday = Ctx::new(ms_at("2026-11-02", 23), ctx_at("2026-11-02", 0).tz);
        start(&conn, &yesterday, plan_id).unwrap();
        // 当天按住过 3 秒，记在当天
        let at = |ms: i64| Ctx::new(ms, yesterday.tz);
        hold(&conn, &at(yesterday.now_ms + 60_000), plan_id, 3000).unwrap();

        // 过了 0 点再按住 5 秒：切开一次，之后不再切
        let midnight = ms_at("2026-11-03", 0);
        hold(&conn, &at(midnight + 65_000), plan_id, 5000).unwrap();
        hold(&conn, &at(midnight + 80_000), plan_id, 2000).unwrap();
        assert_eq!(all(&conn).len(), 2);
        let now = at(midnight + 90_000);
        let day = |date| studied_ms(&conn, &now, plan_id, date);
        assert_eq!(day("2026-11-02"), HOUR_MS - 3000);
        assert_eq!(day("2026-11-03"), 90_000 - 7000);

        // 撤销这两下：接回一条，像没调过一样
        hold(&conn, &now, plan_id, -7000).unwrap();
        let [session] = all(&conn).try_into().unwrap();
        assert_eq!((session.end_at, session.held_ms), (None, 3000));
        assert_eq!(day("2026-11-02"), HOUR_MS - 3000);
        assert_eq!(day("2026-11-03"), 90_000);
    }

    #[test]
    fn holding_across_midnight_counts_on_neither_day() {
        let (conn, plan_id) = setup();
        start(&conn, &ctx_at("2026-11-02", 23), plan_id).unwrap();
        // 23:59:58 按下，00:00:03 松手
        let released = ctx_at("2026-11-03", 0);
        let released = Ctx::new(released.now_ms + 3000, released.tz);
        hold(&conn, &released, plan_id, 5000).unwrap();
        let now = Ctx::new(released.now_ms + 10_000, released.tz);
        assert_eq!(
            studied_ms(&conn, &now, plan_id, "2026-11-02"),
            HOUR_MS - 2000
        );
        assert_eq!(studied_ms(&conn, &now, plan_id, "2026-11-03"), 10_000);
    }

    #[test]
    fn hold_does_nothing_unless_this_plan_is_running() {
        let (mut conn, plan_id) = setup();
        let ctx = ctx_at("2026-11-02", 9);
        let other = create(
            &mut conn,
            &ctx,
            &sample_input(60, "2026-11-01", "2026-11-30"),
        )
        .unwrap();
        start(&conn, &ctx, plan_id).unwrap();
        let later = ctx_at("2026-11-02", 10);
        hold(&conn, &later, other.id, 5000).unwrap();
        assert_eq!(all(&conn)[0].held_ms, 0);

        // 按住时在别处暂停了：不重新开始，也不改那条记录
        stop(&conn, &later).unwrap();
        hold(&conn, &later, plan_id, 5000).unwrap();
        hold(&conn, &later, plan_id, -5000).unwrap();
        assert!(running(&conn).unwrap().is_none());
        assert_eq!(all(&conn)[0].held_ms, 0);
    }

    #[test]
    fn held_time_stays_within_the_record() {
        let (conn, plan_id) = setup();
        let ctx = ctx_at("2026-11-02", 9);
        start(&conn, &ctx, plan_id).unwrap();
        let now = Ctx::new(ctx.now_ms + 4000, ctx.tz);
        hold(&conn, &now, plan_id, 9000).unwrap();
        assert_eq!(all(&conn)[0].held_ms, 4000);
        // 断档时停在最后一次心跳，不早于松手
        assert_eq!(alive_at(&conn), Some(now.now_ms));
        hold(&conn, &now, plan_id, -9000).unwrap();
        assert_eq!(all(&conn)[0].held_ms, 0);

        // 一直按着，没学到 1 秒：当误触丢弃
        hold(&conn, &now, plan_id, 3500).unwrap();
        assert!(stop(&conn, &now).unwrap().is_none());
        assert!(all(&conn).is_empty());
    }

    #[test]
    fn keeping_time_away_keeps_held_time() {
        let (conn, plan_id) = setup();
        let session = start(&conn, &ctx_at("2026-11-02", 9), plan_id).unwrap();
        hold(&conn, &ctx_at("2026-11-02", 10), plan_id, 5000).unwrap();
        stop(&conn, &ctx_at("2026-11-02", 11)).unwrap();
        let back = ctx_at("2026-11-02", 12);
        resume(&conn, &back, session.id).unwrap();
        assert_eq!(
            studied_ms(&conn, &back, plan_id, "2026-11-02"),
            3 * HOUR_MS - 5000
        );
    }

    #[test]
    fn editing_keeps_held_time_until_the_times_change() {
        let (mut conn, plan_id) = setup();
        let ctx = ctx_at("2026-11-02", 9);
        let other = create(
            &mut conn,
            &ctx,
            &sample_input(60, "2026-11-01", "2026-11-30"),
        )
        .unwrap();
        start(&conn, &ctx, plan_id).unwrap();
        let end = Ctx::new(ctx.now_ms + 61_234, ctx.tz);
        hold(&conn, &end, plan_id, 5000).unwrap();
        let session = stop(&conn, &end).unwrap().unwrap();

        let mut input = SessionInput {
            plan_id: other.id,
            start_at: session.start_at,
            end_at: end.now_ms,
            note: "粒子".into(),
        };
        let renamed = update(&conn, &end, session.id, &input).unwrap();
        assert_eq!(
            renamed,
            Session {
                plan_id: other.id,
                note: "粒子".into(),
                ..session
            }
        );

        input.end_at -= 1234;
        let moved = update(&conn, &end, session.id, &input).unwrap();
        assert_eq!((moved.end_at, moved.held_ms), (Some(input.end_at), 0));
    }

    #[test]
    fn timer_from_old_version_starts_heartbeat() {
        let (conn, plan_id) = setup();
        // 旧版本开始的计时没有心跳，升级后不判断断档
        conn.execute(
            "INSERT INTO sessions (plan_id, start_at, source, created_at, updated_at)
             VALUES (?1, ?2, 'timer', ?2, ?2)",
            params![plan_id, ms_at("2026-11-02", 9)],
        )
        .unwrap();
        let ctx = ctx_at("2026-11-02", 10);
        assert_eq!(keep_alive(&conn, &ctx).unwrap(), None);
        assert_eq!(alive_at(&conn), Some(ctx.now_ms));
        assert!(running(&conn).unwrap().is_some());
    }

    #[test]
    fn accidental_tap_is_discarded() {
        let (conn, plan_id) = setup();
        let ctx = ctx_at("2026-11-02", 9);
        start(&conn, &ctx, plan_id).unwrap();
        assert!(stop(&conn, &ctx).unwrap().is_none());
        assert!(
            list_overlapping(&conn, 0, i64::MAX, ctx.now_ms)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn manual_entry_validation() {
        let (conn, plan_id) = setup();
        let ctx = ctx_at("2026-11-03", 12);
        let input = |start: i64, end: i64| SessionInput {
            plan_id,
            start_at: start,
            end_at: end,
            note: String::new(),
        };
        add_manual(
            &conn,
            &ctx,
            &input(ms_at("2026-11-02", 9), ms_at("2026-11-02", 11)),
        )
        .unwrap();
        // 重叠
        assert!(matches!(
            add_manual(
                &conn,
                &ctx,
                &input(ms_at("2026-11-02", 10), ms_at("2026-11-02", 12))
            ),
            Err(AppError::Conflict(_))
        ));
        // 结束早于开始
        assert!(
            add_manual(
                &conn,
                &ctx,
                &input(ms_at("2026-11-02", 15), ms_at("2026-11-02", 14))
            )
            .is_err()
        );
        // 未来时间
        assert!(
            add_manual(
                &conn,
                &ctx,
                &input(ms_at("2026-11-03", 11), ms_at("2026-11-03", 13))
            )
            .is_err()
        );
        // 紧挨着不算重叠
        add_manual(
            &conn,
            &ctx,
            &input(ms_at("2026-11-02", 11), ms_at("2026-11-02", 12)),
        )
        .unwrap();
    }

    #[test]
    fn running_timer_cannot_be_edited() {
        let (conn, plan_id) = setup();
        let session = start(&conn, &ctx_at("2026-11-02", 9), plan_id).unwrap();
        let input = SessionInput {
            plan_id,
            start_at: ms_at("2026-11-02", 8),
            end_at: ms_at("2026-11-02", 9),
            note: String::new(),
        };
        assert!(update(&conn, &ctx_at("2026-11-02", 10), session.id, &input).is_err());
    }

    #[test]
    fn studied_time_splits_at_midnight_and_counts_running_timer() {
        let (conn, plan_id) = setup();
        // 11-02 23:00 ~ 11-03 01:00
        start(&conn, &ctx_at("2026-11-02", 23), plan_id).unwrap();
        stop(&conn, &ctx_at("2026-11-03", 1)).unwrap();
        // 11-03 09:00 开始，到 10:30 仍在计时
        start(&conn, &ctx_at("2026-11-03", 9), plan_id).unwrap();
        let now = ctx_at("2026-11-03", 10);
        let now = Ctx::new(now.now_ms + HOUR_MS / 2, now.tz);

        let studied = studied_by_plan_day(&conn, &now, d("2026-11-02"), d("2026-11-03")).unwrap();
        assert_eq!(studied[&(plan_id, d("2026-11-02"))], 3600);
        assert_eq!(studied[&(plan_id, d("2026-11-03"))], 3600 + 5400);
    }
}

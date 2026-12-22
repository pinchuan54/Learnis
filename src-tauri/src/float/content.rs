//! 悬浮窗要显示的内容：从计时状态、设置和主窗口正在拨动的读数拼出来。
//! 这些变了才重新拼一份，秒数由 [`Clock`] 自己往前走，不用每秒查数据库。

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use super::stage::Pose;
use crate::domain::settings::{self, FloatFlow, FloatForm, FloatSkin, Settings, TimerDisplay};
use crate::domain::{Ctx, overview, plans};
use crate::error::AppResult;
use crate::skin::Reading;
use crate::time::{day_start_ms, next_day};

/// 今天已学多少：`at` 那一刻是 `studied_ms`，在计时就一直往前走
#[derive(Debug, Clone, Copy, PartialEq)]
struct Clock {
    studied_ms: i64,
    at: i64,
    running: bool,
}

impl Clock {
    fn studied_ms_at(&self, now: i64) -> i64 {
        let gone = if self.running { now - self.at } else { 0 };
        self.studied_ms + gone.max(0)
    }

    /// 走到下一个整秒是什么时候
    fn next_second(&self, now: i64) -> Option<i64> {
        self.running
            .then(|| now + 1000 - self.studied_ms_at(now).rem_euclid(1000))
    }
}

/// 主窗口「今天」页的表正在显示的读数：拨动调整中、刚开始 / 暂停时比数据库新
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Live {
    plan_id: i64,
    /// 表上的今天已学，整秒
    seconds: i64,
    /// 这个读数对应的时刻
    at: i64,
    /// 表上实际用的正计时 / 倒计时
    display: TimerDisplay,
}

/// 从数据库读出来的部分
#[derive(Debug, Clone)]
pub struct Source {
    pub settings: Settings,
    clock: Clock,
    plan: Option<Shown>,
    /// 到这个时刻要重新读一次：过了 0 点，今天已学从头算
    pub expires_at: i64,
}

/// 显示的是哪个计划：正在计时的，或者最近用过的
#[derive(Debug, Clone)]
struct Shown {
    id: i64,
    color: String,
    /// 今天的目标，秒
    target: i64,
}

impl Source {
    pub fn load(conn: &Connection) -> AppResult<Self> {
        Self::load_at(conn, &Ctx::load(conn)?)
    }

    fn load_at(conn: &Connection, ctx: &Ctx) -> AppResult<Self> {
        let status = overview::timer_status(conn, ctx)?;
        let plan = match status.plan_today {
            Some(today) => Some(Shown {
                id: today.plan_id,
                color: plans::get(conn, today.plan_id)?.color,
                target: today.target_minutes * 60,
            }),
            None => None,
        };
        Ok(Self {
            settings: settings::get(conn)?,
            clock: Clock {
                studied_ms: status.studied_ms,
                at: ctx.now_ms,
                running: status.running.is_some(),
            },
            plan,
            expires_at: day_start_ms(next_day(ctx.today), ctx.tz),
        })
    }
}

/// 悬浮窗的样子，设置里选的
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Look {
    pub skin: FloatForm,
    pub options: Options,
    pub dark: bool,
    /// 大小，百分比
    pub scale: i64,
    pub grip: bool,
    /// 不用时变淡
    pub dim: bool,
    pub locked: bool,
}

/// 皮肤的选项
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Options {
    pub flow: FloatFlow,
    /// 显示今天的进度（翻页的细线单独一个开关）
    pub today: bool,
    /// 开始 / 暂停按钮一直显示
    pub pin: bool,
}

impl Options {
    /// 名字和值，和推给网页的一样
    pub fn each(&self) -> [(&'static str, String); 3] {
        [
            ("flow", name(self.flow)),
            ("today", self.today.to_string()),
            ("pin", self.pin.to_string()),
        ]
    }
}

/// 枚举在设置里存成什么
pub fn name(value: impl Serialize) -> String {
    match serde_json::to_value(value) {
        Ok(serde_json::Value::String(name)) => name,
        _ => String::new(),
    }
}

/// 推给画面的一份：这一刻的读数和样子
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct View {
    pub reading: Reading,
    #[serde(flatten)]
    pub look: Look,
    #[serde(flatten)]
    pub pose: Pose,
}

impl View {
    /// 看着一样，只差走到这一秒的几分之几
    pub fn looks_like(&self, other: &Self) -> bool {
        let (a, b) = (&self.reading, &other.reading);
        (&self.look, self.pose) == (&other.look, other.pose)
            && (&a.texts, a.dir, a.progress) == (&b.texts, b.dir, b.progress)
            && (&a.state, &a.colors) == (&b.state, &b.colors)
    }
}

/// 悬浮窗现在的全部内容
#[derive(Debug, Clone, PartialEq)]
pub struct Content {
    clock: Clock,
    color: String,
    target: i64,
    display: TimerDisplay,
    look: Look,
}

impl Content {
    /// `live` 是主窗口的表；`dark` 是系统现在是不是深色
    pub fn new(source: &Source, live: Option<&Live>, dark: bool) -> Self {
        let Source {
            settings,
            clock,
            plan,
            ..
        } = source;
        let plan_id = plan.as_ref().map(|plan| plan.id);
        let form = settings.float_form;
        Self {
            clock: match live {
                // 比数据库新、又是同一个计划，才听它的
                Some(live) if live.at > clock.at && Some(live.plan_id) == plan_id => Clock {
                    studied_ms: live.seconds * 1000,
                    at: live.at,
                    ..*clock
                },
                _ => *clock,
            },
            color: plan.as_ref().map_or("blue", |plan| &plan.color).to_owned(),
            target: plan.as_ref().map_or(0, |plan| plan.target),
            // 正 / 倒计时跟着主窗口的表，看的是别的计划也跟；主窗口不在「今天」页时用设置里的默认显示
            display: live.map_or(settings.timer_display, |live| live.display),
            look: Look {
                skin: form,
                options: Options {
                    flow: settings.float_flow,
                    today: match form {
                        FloatForm::Flip => settings.float_flip_progress,
                        _ => settings.float_progress,
                    },
                    pin: settings.float_pin_button && form != FloatForm::Dial,
                },
                dark: match settings.float_skin {
                    FloatSkin::Light => false,
                    FloatSkin::Dark => true,
                    FloatSkin::System => dark,
                },
                scale: settings.float_scale,
                grip: settings.float_grip,
                dim: settings.float_dim,
                locked: settings.float_locked,
            },
        }
    }

    /// `scale` 是现在显示多大（拖角时和设置里的不一样）
    pub fn view(&self, now: i64, scale: i64, pose: Pose) -> View {
        View {
            reading: Reading::new(
                self.clock.studied_ms_at(now) as f64 / 1000.0,
                self.target,
                self.display,
                self.clock.running,
                &self.color,
                self.look.dark,
            ),
            look: Look {
                scale,
                ..self.look.clone()
            },
            pose,
        }
    }

    /// 下一次要换读数是什么时候；没在计时就一直不变
    pub fn next_tick(&self, now: i64) -> Option<i64> {
        self.clock.next_second(now)
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::domain::plans::{create, sample_input};
    use crate::domain::testing::{HOUR_MS, conn, ctx_at, ms_at};
    use crate::domain::{corrections, sessions};
    use serde_json::json;

    /// 11 月每天 20 分钟的计划，2 日 9 点开始计时
    pub fn studying() -> Connection {
        let mut conn = conn();
        let input = sample_input(600, "2026-11-01", "2026-11-30");
        let plan = create(&mut conn, &ctx_at("2026-11-01", 0), &input).unwrap();
        sessions::start(&conn, &ctx_at("2026-11-02", 9), plan.id).unwrap();
        conn
    }

    pub fn source(conn: &Connection, now: i64) -> Source {
        Source::load_at(conn, &Ctx::new(now, chrono_tz::Tz::UTC)).unwrap()
    }

    fn content(conn: &Connection, now: i64) -> Content {
        Content::new(&source(conn, now), None, false)
    }

    fn clock_at(content: &Content, now: i64) -> String {
        content.view(now, 100, Pose::default()).reading.texts.clock
    }

    #[test]
    fn clock_runs_by_itself_and_ticks_on_whole_seconds() {
        let conn = studying();
        let start = ms_at("2026-11-02", 9);
        // 过了 5.3 秒读的数据库
        let content = content(&conn, start + 5_300);
        assert_eq!(clock_at(&content, start + 5_300), "19:55");
        assert_eq!(content.next_tick(start + 5_300), Some(start + 6_000));
        assert_eq!(clock_at(&content, start + 6_000), "19:54");
        assert_eq!(content.next_tick(start + 6_000), Some(start + 7_000));
        // 学过目标：多学的前面加「+」
        assert_eq!(clock_at(&content, start + 20 * 60_000 + 1_000), "+0:01");
    }

    #[test]
    fn paused_clock_stays_still() {
        let conn = studying();
        let stop = ctx_at("2026-11-02", 10);
        sessions::stop(&conn, &stop).unwrap();
        let content = content(&conn, stop.now_ms);
        assert_eq!(content.next_tick(stop.now_ms), None);
        let later = content
            .view(stop.now_ms + HOUR_MS, 100, Pose::default())
            .reading;
        assert_eq!(later.texts.clock, "+40:00");
        assert!(!later.state.running);
    }

    #[test]
    fn starts_over_at_midnight() {
        let conn = studying();
        let read = source(&conn, ms_at("2026-11-02", 23));
        assert_eq!(read.expires_at, ms_at("2026-11-03", 0));
        // 计时还开着，过了 0 点只算新的一天
        let now = ms_at("2026-11-03", 0) + 2_000;
        assert_eq!(clock_at(&content(&conn, now), now), "19:58");
    }

    #[test]
    fn follows_the_main_window_while_it_is_newer() {
        let conn = studying();
        let now = ms_at("2026-11-02", 9) + 5_000;
        let read = source(&conn, now);
        let live = Live {
            plan_id: 1,
            seconds: 600,
            at: now + 100,
            display: TimerDisplay::CountUp,
        };
        let shown = |live: Live| clock_at(&Content::new(&read, Some(&live), false), now + 1_100);
        assert_eq!(shown(live.clone()), "10:01");
        // 数据库更新了就用数据库的，正 / 倒计时仍跟着主窗口
        let stale = Live {
            at: now - 1,
            ..live.clone()
        };
        assert_eq!(shown(stale), "0:06");
        // 主窗口在看别的计划
        assert_eq!(shown(Live { plan_id: 2, ..live }), "0:06");
    }

    #[test]
    fn corrections_keep_the_fraction() {
        let conn = studying();
        let ctx = Ctx::new(ms_at("2026-11-02", 9) + 5_300, chrono_tz::Tz::UTC);
        corrections::add_today(&conn, &ctx, 1, 60).unwrap();
        let read = Source::load_at(&conn, &ctx).unwrap();
        assert_eq!(read.clock.studied_ms, 65_300);
    }

    #[test]
    fn no_plan_shows_zero() {
        let conn = conn();
        let now = ms_at("2026-11-02", 9);
        let content = content(&conn, now);
        assert_eq!(clock_at(&content, now), "0:00");
        assert_eq!(content.next_tick(now), None);
    }

    #[test]
    fn look_comes_from_settings() {
        let conn = conn();
        let look = |patch, dark| {
            settings::update(&conn, &patch).unwrap();
            Content::new(&source(&conn, 0), None, dark).look
        };
        // 默认跟随系统
        let first = look(json!({}), true);
        assert!(first.dark && first.options.today && !first.options.pin);
        assert!(!look(json!({ "floatSkin": "light" }), true).dark);
        let pinned = look(
            json!({ "floatSkin": "dark", "floatPinButton": true }),
            false,
        );
        assert!(pinned.dark && pinned.options.pin);
        // 翻页的进度细线单独一个开关；小圆表没有「按钮一直显示」
        assert!(!look(json!({ "floatForm": "flip" }), false).options.today);
        assert!(!look(json!({ "floatForm": "dial" }), false).options.pin);
    }
}

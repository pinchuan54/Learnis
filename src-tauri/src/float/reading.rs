//! 悬浮窗这一刻显示什么：表上的数、今天的进度、第几轮、颜色。皮肤只管样子，规则都在这里。
//!
//! 读数规则和主窗口的 `src/lib/readout.ts` 是同一套，两边的测试读同一张表 `src/lib/readout.cases.json`。

use serde::Serialize;

use super::colors;
use crate::domain::settings::TimerDisplay;

/// 学过目标后最多加深到第几轮
const DEEPEST: i64 = 3;
/// 进度分成这么多格（一格不到一个像素），跨过一格才动：每秒的变化小到看不出来，不分格等于一直在重画
const STEPS: f64 = 400.0;
/// 刚开始和快到头时至少留这么一丝：小圆表的弧线两头是圆的，再短也看得见一个点
const SLIVER: f64 = 1e-4;

/// 每走一秒交给播放器一份，字段和 `skins/` 的格式说明一致
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Reading {
    pub texts: Texts,
    /// 今天已学多少秒，一直在变大
    pub studied: f64,
    /// 表上的秒数，和它在变大（1）还是变小（-1）
    pub seconds: f64,
    pub dir: i8,
    /// 今天的进度，0 ~ 1，一格一格走
    pub progress: f64,
    pub state: State,
    pub colors: Colors,
}

/// 表上的字。空的不显示，也不占地方
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Texts {
    /// 整段时间：不到 1 小时是「分:秒」，之后是「时:分:秒」，多学的前面带「+」
    pub clock: String,
    /// 时:分，不到 1 小时也带「0:」
    pub hm: String,
    pub h: String,
    pub mm: String,
    pub ss: String,
    pub sign: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct State {
    pub running: bool,
    /// 学过今天的目标了
    pub over: bool,
    /// 进度亮的是还剩的那一段（倒计时），不是走过的
    pub drain: bool,
    /// 进度下面垫着整条的上一轮
    pub under: bool,
    /// 没学满是 0，学过目标后是第几轮
    pub level: u8,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Colors {
    pub plan: &'static str,
    /// 当前强调色：没学满是计划色，之后一轮比一轮深
    pub accent: &'static str,
    /// 垫在下面的上一轮的颜色
    pub under: &'static str,
}

/// 表上显示什么
#[derive(Debug, PartialEq)]
struct Readout {
    count_down: bool,
    over: bool,
    /// 前面加「+」：倒计时学过目标后，显示的是多学的
    extra: bool,
    seconds: i64,
    dir: i8,
}

/// 倒计时显示剩余，学过目标后显示多学的；没有目标时按正计时显示
fn readout(display: TimerDisplay, target: i64, learned: i64) -> Readout {
    let count_down = display == TimerDisplay::CountDown && target > 0;
    let over = target > 0 && learned > target;
    let extra = count_down && over;
    let dir = if count_down && !over { -1 } else { 1 };
    let from = if count_down { target } else { 0 };
    Readout {
        count_down,
        over,
        extra,
        seconds: i64::from(dir) * (learned - from),
        dir,
    }
}

/// 今天的进度
#[derive(Debug, PartialEq)]
struct Timeline {
    at: f64,
    drain: bool,
    level: u8,
    /// 垫在下面的是哪一轮：0 是学满目标的计划色，1、2 是第几轮
    under: Option<u8>,
}

/// 今天的进度是一条时间线，「现在」在 `at`（0 ~ 1）处，永远从左往右走：
/// - 正计时亮走过的；倒计时（`drain`）亮还剩的；
/// - 学过目标后，超出的时间按今天的目标一轮一轮算（目标 3 小时，多学的每 3 小时是一轮），每一轮从左边涨满，
///   颜色一轮比一轮深，到第 3 轮不再加深。下面垫着整条的上一轮；第一轮正计时垫着学满的计划色，倒计时是空的；
/// - 今天没有目标时：没学过是空的，学了就算第一轮学满。
fn timeline(learned: i64, target: i64, count_down: bool) -> Timeline {
    if learned <= target {
        let at = if target > 0 {
            learned as f64 / target as f64
        } else {
            0.0
        };
        return Timeline {
            at,
            drain: count_down,
            level: 0,
            under: None,
        };
    }
    if target == 0 {
        return Timeline {
            at: 1.0,
            drain: false,
            level: 1,
            under: None,
        };
    }
    let extra = learned - target;
    let round = extra / target;
    Timeline {
        at: (extra % target) as f64 / target as f64,
        drain: false,
        level: (round + 1).min(DEEPEST) as u8,
        under: match round {
            0 if count_down => None,
            _ => Some(round.min(DEEPEST - 1) as u8),
        },
    }
}

impl Reading {
    /// `learned` 是今天已学（秒，带小数），`target` 是今天的目标（秒）
    pub fn new(
        learned: f64,
        target: i64,
        display: TimerDisplay,
        running: bool,
        plan_color: &str,
        dark: bool,
    ) -> Self {
        let whole = learned.floor() as i64;
        let shown = readout(display, target, whole);
        let line = timeline(whole, target, shown.count_down);
        let color = |level: u8| match level {
            0 => colors::plan(plan_color, dark),
            _ => colors::over(level, dark),
        };
        let sign = if shown.extra { "+" } else { "" };
        let (h, m, s) = (
            shown.seconds / 3600,
            shown.seconds % 3600 / 60,
            shown.seconds % 60,
        );
        Self {
            texts: Texts {
                clock: if h > 0 {
                    format!("{sign}{h}:{m:02}:{s:02}")
                } else {
                    format!("{sign}{m}:{s:02}")
                },
                hm: format!("{sign}{h}:{m:02}"),
                h: if h > 0 { h.to_string() } else { String::new() },
                mm: format!("{m:02}"),
                ss: format!("{s:02}"),
                sign: sign.into(),
            },
            studied: learned,
            seconds: shown.seconds as f64 + f64::from(shown.dir) * learned.fract(),
            dir: shown.dir,
            progress: stepped(line.at),
            state: State {
                running,
                over: shown.over,
                drain: line.drain,
                under: line.under.is_some(),
                level: line.level,
            },
            colors: Colors {
                plan: color(0),
                accent: color(line.level),
                under: color(line.under.unwrap_or(0)),
            },
        }
    }
}

/// 进度一格一格走。没到头就不会提前变空或填满
fn stepped(at: f64) -> f64 {
    if at <= 0.0 || at >= 1.0 {
        return at;
    }
    ((at * STEPS).round() / STEPS).clamp(SLIVER, 1.0 - SLIVER)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;

    const HOUR: i64 = 3600;

    #[derive(Deserialize)]
    struct Case {
        name: String,
        display: TimerDisplay,
        target: i64,
        learned: i64,
        shown: Shown,
    }

    #[derive(Deserialize)]
    struct Shown {
        sign: String,
        seconds: i64,
        dir: i8,
        over: bool,
    }

    /// 和主窗口的测试读同一张表
    #[test]
    fn same_rules_as_the_main_window() {
        let cases: Vec<Case> =
            serde_json::from_str(include_str!("../../../src/lib/readout.cases.json")).unwrap();
        assert!(!cases.is_empty());
        for case in cases {
            let shown = readout(case.display, case.target, case.learned);
            let sign = if shown.extra { "+" } else { "" };
            assert_eq!(
                (sign, shown.seconds, shown.dir, shown.over),
                (
                    case.shown.sign.as_str(),
                    case.shown.seconds,
                    case.shown.dir,
                    case.shown.over
                ),
                "{}",
                case.name
            );
        }
    }

    fn at(at: f64, drain: bool, level: u8, under: Option<u8>) -> Timeline {
        Timeline {
            at,
            drain,
            level,
            under,
        }
    }

    #[test]
    fn progress_lights_what_is_done_or_what_is_left() {
        assert_eq!(timeline(900, HOUR, false), at(0.25, false, 0, None));
        assert_eq!(timeline(900, HOUR, true), at(0.25, true, 0, None));
        assert_eq!(timeline(HOUR, HOUR, true), at(1.0, true, 0, None));
    }

    #[test]
    fn overtime_fills_again_and_gets_deeper() {
        // 第一轮：正计时垫着学满的计划色，倒计时下面是空的
        assert_eq!(timeline(4500, HOUR, false), at(0.25, false, 1, Some(0)));
        assert_eq!(timeline(4500, HOUR, true), at(0.25, false, 1, None));
        // 每多学一个目标的时长就加深一轮，垫着上一轮，到第 3 轮封顶
        assert_eq!(
            timeline(2 * HOUR + 900, HOUR, true),
            at(0.25, false, 2, Some(1))
        );
        assert_eq!(timeline(3 * HOUR, HOUR, false), at(0.0, false, 3, Some(2)));
        assert_eq!(
            timeline(6 * HOUR + 1800, HOUR, false),
            at(0.5, false, 3, Some(2))
        );
    }

    #[test]
    fn without_a_target_any_study_counts_as_full() {
        assert_eq!(timeline(0, 0, false), at(0.0, false, 0, None));
        assert_eq!(timeline(60, 0, false), at(1.0, false, 1, None));
    }

    #[test]
    fn progress_moves_in_steps_and_never_ends_early() {
        assert_eq!((stepped(0.0), stepped(1.0)), (0.0, 1.0));
        assert_eq!((stepped(0.25), stepped(0.2509)), (0.25, 0.25));
        assert_eq!((stepped(0.0003), stepped(0.9997)), (SLIVER, 1.0 - SLIVER));
    }

    fn reading(learned: f64, target: i64, display: TimerDisplay) -> Reading {
        Reading::new(learned, target, display, true, "teal", true)
    }

    #[test]
    fn texts_follow_the_length() {
        let texts = |learned, target| reading(learned, target, TimerDisplay::CountDown).texts;
        // 还剩 24:07
        let short = texts(5.0, 24 * 60 + 12);
        assert_eq!((short.clock.as_str(), short.hm.as_str()), ("24:07", "0:24"));
        assert_eq!(
            (short.h.as_str(), short.mm.as_str(), short.ss.as_str()),
            ("", "24", "07")
        );
        let long = texts(0.0, HOUR + 24 * 60 + 7);
        assert_eq!((long.clock.as_str(), long.hm.as_str()), ("1:24:07", "1:24"));
        assert_eq!((long.h.as_str(), long.sign.as_str()), ("1", ""));
        // 多学了 1:02
        let extra = texts(3662.0, HOUR);
        assert_eq!(
            (extra.clock.as_str(), extra.hm.as_str()),
            ("+1:02", "+0:01")
        );
        assert_eq!((extra.h.as_str(), extra.sign.as_str()), ("", "+"));
    }

    #[test]
    fn colors_follow_the_round() {
        let colors = |learned| reading(learned, HOUR, TimerDisplay::CountUp).colors;
        assert_eq!(colors(900.0).accent, "#40c8e0");
        let first = colors(4500.0);
        assert_eq!((first.accent, first.under), ("#ff9f0a", "#40c8e0"));
        let second = colors(8100.0);
        assert_eq!((second.accent, second.under), ("#ff8029", "#ff9f0a"));
        assert_eq!(second.plan, "#40c8e0");
    }

    #[test]
    fn fraction_moves_with_the_shown_number() {
        let close = |a: f64, b: f64| assert!((a - b).abs() < 1e-9, "{a} != {b}");
        // 已学 10.25 秒，目标 60 秒：表上是 0:50，正往下走，实际还剩 49.75
        let down = reading(10.25, 60, TimerDisplay::CountDown);
        assert_eq!(down.texts.clock, "0:50");
        close(down.seconds, 49.75);
        close(reading(10.25, 60, TimerDisplay::CountUp).seconds, 10.25);
    }
}

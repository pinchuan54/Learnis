//! 悬浮窗的内容从这里推出去。一个线程等着两件事：数据变了，或者走到了下一个整秒；
//! 算好这一刻显示什么，和上次看着不一样才推给画面。没开悬浮窗时一直睡着，没在计时时一分钟醒一次。

use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::Duration;

use chrono::Utc;
use tauri::{AppHandle, Emitter, Listener, Manager, Runtime};

use super::LABEL;
use super::content::{Content, Live, Source, View};
use crate::db::Db;
use crate::desktop::{DATA_CHANGED_EVENT, TIMER_CHANGED_EVENT};
use crate::error::AppResult;

const VIEW_EVENT: &str = "float-view";
/// 主窗口「今天」页的表：每走一秒、拖动中、切换正 / 倒计时就发一次，离开那一页发 null
const LIVE_EVENT: &str = "live-timer";
/// 最长睡多久（毫秒）：睡眠醒来、改了系统时间，最多晚这么久发现
const LONGEST_NAP: i64 = 60_000;
/// 醒来的时刻和约好的差这么多（毫秒），说明电脑睡过或者改过系统时间
const OVERSLEPT: i64 = 2_000;

pub enum Signal {
    /// 计划、计时、设置变了
    Changed,
    Live(Option<Live>),
    /// 系统换了深浅色
    Dark(bool),
    /// 画面准备好了，要一份
    Ready,
    Closed,
}

struct Feed(Sender<Signal>);

pub fn setup<R: Runtime>(app: &AppHandle<R>) {
    let (sender, signals) = mpsc::channel();
    for event in [TIMER_CHANGED_EVENT, DATA_CHANGED_EVENT] {
        let sender = sender.clone();
        app.listen_any(event, move |_| drop(sender.send(Signal::Changed)));
    }
    let live = sender.clone();
    app.listen_any(LIVE_EVENT, move |event| {
        let reading = serde_json::from_str(event.payload()).unwrap_or_default();
        let _ = live.send(Signal::Live(reading));
    });
    app.manage(Feed(sender));
    let app = app.clone();
    thread::spawn(move || run(&app, &signals));
}

pub fn send<R: Runtime>(app: &AppHandle<R>, signal: Signal) {
    if let Some(feed) = app.try_state::<Feed>() {
        let _ = feed.0.send(signal);
    }
}

fn run<R: Runtime>(app: &AppHandle<R>, signals: &Receiver<Signal>) {
    let now = || Utc::now().timestamp_millis();
    let mut state = State::default();
    let mut wake = None;
    loop {
        let nap = wake.map_or(Duration::MAX, |at: i64| {
            Duration::from_millis((at - now()).max(0) as u64)
        });
        match signals.recv_timeout(nap) {
            // 拖动主窗口的表时一秒来几十个，攒着的一起处理
            Ok(first) => std::iter::once(first)
                .chain(signals.try_iter())
                .for_each(|signal| state.take(signal)),
            Err(RecvTimeoutError::Timeout) => {
                if wake.is_some_and(|at| (now() - at).abs() > OVERSLEPT) {
                    state.source = None;
                }
            }
            Err(RecvTimeoutError::Disconnected) => return,
        }
        wake = state.open.then(|| {
            let (view, at) =
                state.step(now(), || app.state::<Db>().with(|conn| Source::load(conn)));
            if let Some(view) = view {
                let _ = app.emit_to(LABEL, VIEW_EVENT, view);
            }
            at
        });
    }
}

#[derive(Default)]
struct State {
    open: bool,
    dark: bool,
    live: Option<Live>,
    /// 从数据库读出来的，空的时候要重新读
    source: Option<Source>,
    /// 上次推出去的
    shown: Option<View>,
}

impl State {
    fn take(&mut self, signal: Signal) {
        match signal {
            Signal::Changed => self.source = None,
            Signal::Live(live) => self.live = live,
            Signal::Dark(dark) => self.dark = dark,
            Signal::Ready => (self.open, self.shown) = (true, None),
            Signal::Closed => (self.open, self.source) = (false, None),
        }
    }

    /// 算出 `now` 这一刻的内容：要推的（和上次看着一样就没有），以及下次什么时候醒
    fn step(&mut self, now: i64, load: impl FnOnce() -> AppResult<Source>) -> (Option<View>, i64) {
        let latest = now + LONGEST_NAP;
        let source = match self.source.take().filter(|source| now < source.expires_at) {
            Some(source) => source,
            None => match load() {
                Ok(source) => source,
                Err(err) => {
                    eprintln!("读取悬浮窗的内容失败：{err}");
                    return (None, latest);
                }
            },
        };
        let content = Content::new(&source, self.live.as_ref(), self.dark);
        let wake = content
            .next_tick(now)
            .unwrap_or(latest)
            .min(source.expires_at)
            .min(latest);
        self.source = Some(source);

        let view = content.view(now);
        if self.shown.as_ref().is_some_and(|old| old.looks_like(&view)) {
            return (None, wake);
        }
        self.shown = Some(view.clone());
        (Some(view), wake)
    }
}

#[cfg(test)]
mod tests {
    use super::super::content::tests::{source, studying};
    use super::*;
    use crate::domain::sessions;
    use crate::domain::testing::{ctx_at, ms_at};

    fn clock(pushed: &(Option<View>, i64)) -> Option<&str> {
        pushed
            .0
            .as_ref()
            .map(|view| view.reading.texts.clock.as_str())
    }

    #[test]
    fn pushes_once_a_second_while_studying() {
        let conn = studying();
        let start = ms_at("2026-11-02", 9);
        let mut state = State::default();
        let first = state.step(start + 300, || Ok(source(&conn, start + 300)));
        assert_eq!((clock(&first), first.1), (Some("20:00"), start + 1_000));
        // 同一秒里又有动静：看着没变就不推，也不用重新读
        let again = state.step(start + 700, || unreachable!());
        assert_eq!((clock(&again), again.1), (None, start + 1_000));
        let next = state.step(start + 1_000, || unreachable!());
        assert_eq!((clock(&next), next.1), (Some("19:59"), start + 2_000));
    }

    #[test]
    fn reads_again_only_when_something_changed() {
        let conn = studying();
        let start = ms_at("2026-11-02", 9);
        let mut state = State::default();
        state.step(start, || Ok(source(&conn, start)));
        sessions::stop(&conn, &ctx_at("2026-11-02", 10)).unwrap();
        state.take(Signal::Changed);
        let now = ms_at("2026-11-02", 10);
        let paused = state.step(now, || Ok(source(&conn, now)));
        assert_eq!(clock(&paused), Some("+40:00"));
        assert!(!paused.0.as_ref().unwrap().reading.state.running);
        // 没在计时：隔一分钟才看一眼
        assert_eq!(paused.1, now + LONGEST_NAP);
    }

    #[test]
    fn midnight_reads_the_new_day() {
        let conn = studying();
        let midnight = ms_at("2026-11-03", 0);
        let mut state = State::default();
        let before = state.step(midnight - 400, || Ok(source(&conn, midnight - 400)));
        assert_eq!(before.1, midnight);
        let after = state.step(midnight, || Ok(source(&conn, midnight)));
        assert_eq!(clock(&after), Some("20:00"));
    }

    #[test]
    fn a_new_page_gets_everything_again() {
        let conn = studying();
        let start = ms_at("2026-11-02", 9);
        let mut state = State::default();
        state.step(start, || Ok(source(&conn, start)));
        state.take(Signal::Ready);
        let again = state.step(start + 100, || unreachable!());
        assert_eq!(clock(&again), Some("20:00"));
    }
}

//! 悬浮窗的全部状态都在这一个线程里：显示什么、窗口在哪。它等着有动静（数据变了、画面报告按下或松手），
//! 或者走到下一个整秒，算好以后和上次不一样才交给画面。没开悬浮窗时一直睡着，没在计时时一分钟醒一次。

use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::Duration;

use chrono::Utc;
use serde_json::json;
use tauri::{AppHandle, Listener, Manager, Runtime};

use super::content::{Content, Live, Source, View};
use super::placement::{Placement, Point, Rect};
use super::stage::{Done, Part, Shape, Stage};
use super::{PLACEMENT_KEY, web};
use crate::db::Db;
use crate::desktop::{self, DATA_CHANGED_EVENT, TIMER_CHANGED_EVENT};
use crate::domain::settings;
use crate::error::AppResult;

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
    /// 画面量了自己多大
    Fit(Shape),
    /// 按下、按着移动、松手。`window` 是按下时窗口左上角在哪
    Press {
        part: Part,
        cursor: Point,
        window: Point,
    },
    Drag(Point),
    Release(Part, Point),
    /// 窗口所在屏幕的显示缩放变了
    Rescaled(f64),
    /// 旧版本留下的位置
    Placed(Placement),
}

impl Signal {
    /// 要先看一眼现在有哪几块屏幕。拖着的时候一秒几十次，用按下时看到的
    fn needs_screens(&self) -> bool {
        use Signal::{Changed, Fit, Placed, Press, Rescaled};
        matches!(
            self,
            Changed | Fit(_) | Press { .. } | Rescaled(_) | Placed(_)
        )
    }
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
    match app
        .state::<Db>()
        .with(|conn| settings::load(conn, PLACEMENT_KEY))
    {
        Ok(placement) => state.stage.place(placement.unwrap_or_default()),
        Err(err) => eprintln!("读取悬浮窗的位置失败：{err}"),
    }
    let mut wake = None;
    loop {
        let nap = wake.map_or(Duration::MAX, |at: i64| {
            Duration::from_millis((at - now()).max(0) as u64)
        });
        match signals.recv_timeout(nap) {
            // 拖动时一秒来几十个，攒着的一起处理
            Ok(first) => {
                for signal in std::iter::once(first).chain(signals.try_iter()) {
                    if signal.needs_screens() {
                        state.stage.see(web::screens(app));
                    }
                    if let Some(done) = state.take(signal) {
                        finish(app, done);
                    }
                }
            }
            Err(RecvTimeoutError::Timeout) => {
                if wake.is_some_and(|at| (now() - at).abs() > OVERSLEPT) {
                    state.source = None;
                }
            }
            Err(RecvTimeoutError::Disconnected) => return,
        }
        wake = state.open.then(|| {
            let step = state.step(now(), || app.state::<Db>().with(|conn| Source::load(conn)));
            if let Some(window) = step.window {
                web::put(app, window);
            }
            if step.appear {
                web::show(app);
            }
            if let Some(view) = step.view {
                web::draw(app, &view);
            }
            step.wake
        });
    }
}

/// 松手以后要做的事
fn finish<R: Runtime>(app: &AppHandle<R>, done: Done) {
    match done {
        // 悬浮窗自己就看得见，不发通知。还没有计划就打开主窗口去建
        Done::Click => desktop::switch_timer(app, true),
        Done::Scaled(scale) => super::save(app, |_| json!({ "floatScale": scale })),
        Done::Moved(placement) => {
            let saved = app
                .state::<Db>()
                .with(|conn| settings::save(conn, PLACEMENT_KEY, &placement));
            if let Err(err) = saved {
                eprintln!("保存悬浮窗的位置失败：{err}");
            }
        }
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
    stage: Stage,
    /// 窗口已经摆好、显示出来了
    visible: bool,
}

/// 这一刻要画面做的事
struct Step {
    /// 窗口摆到这里
    window: Option<Rect>,
    /// 第一次摆好了，显示出来
    appear: bool,
    /// 画这个
    view: Option<View>,
    /// 下次什么时候醒
    wake: i64,
}

impl State {
    fn take(&mut self, signal: Signal) -> Option<Done> {
        match signal {
            Signal::Changed => self.source = None,
            Signal::Live(live) => self.live = live,
            Signal::Dark(dark) => self.dark = dark,
            Signal::Ready => self.restart(true),
            Signal::Closed => self.restart(false),
            Signal::Fit(shape) => self.stage.fit(shape),
            Signal::Press {
                part,
                cursor,
                window,
            } => self.stage.press(part, cursor, window),
            Signal::Drag(cursor) => self.stage.drag(cursor),
            Signal::Release(part, cursor) => {
                self.stage.drag(cursor);
                let done = self.stage.release(part);
                if matches!(done, Some(Done::Scaled(_))) {
                    self.source = None;
                }
                return done;
            }
            Signal::Rescaled(dpr) => self.stage.rescale(dpr),
            Signal::Placed(placement) => self.stage.place(placement),
        }
        None
    }

    /// 画面重新打开了，或者关了
    fn restart(&mut self, open: bool) {
        self.stage.reset();
        (self.open, self.visible) = (open, false);
        (self.source, self.shown) = (None, None);
    }

    /// 算出 `now` 这一刻要做的事。内容、窗口位置和上次一样就不用再给
    fn step(&mut self, now: i64, load: impl FnOnce() -> AppResult<Source>) -> Step {
        let latest = now + LONGEST_NAP;
        let source = match self.source.take().filter(|source| now < source.expires_at) {
            Some(source) => source,
            None => match load() {
                Ok(source) => source,
                Err(err) => {
                    eprintln!("读取悬浮窗的内容失败：{err}");
                    return Step {
                        window: None,
                        appear: false,
                        view: None,
                        wake: latest,
                    };
                }
            },
        };
        let look = &source.settings;
        self.stage.follow(look.float_scale, look.float_locked);
        let content = Content::new(&source, self.live.as_ref(), self.dark);
        let wake = content
            .next_tick(now)
            .unwrap_or(latest)
            .min(source.expires_at)
            .min(latest);
        self.source = Some(source);

        let window = self.stage.take_window();
        let appear = window.is_some() && !std::mem::replace(&mut self.visible, true);
        let view = content.view(now, self.stage.scale(), self.stage.pose());
        let same = self.shown.as_ref().is_some_and(|old| old.looks_like(&view));
        if !same {
            self.shown = Some(view.clone());
        }
        Step {
            window,
            appear,
            view: (!same).then_some(view),
            wake,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::content::tests::{source, studying};
    use super::super::placement::Screen;
    use super::super::stage::Held;
    use super::*;
    use crate::domain::sessions;
    use crate::domain::testing::{ctx_at, ms_at};

    fn clock(step: &Step) -> Option<&str> {
        let view = step.view.as_ref()?;
        Some(&view.reading.texts.clock)
    }

    #[test]
    fn pushes_once_a_second_while_studying() {
        let conn = studying();
        let start = ms_at("2026-11-02", 9);
        let mut state = State::default();
        let first = state.step(start + 300, || Ok(source(&conn, start + 300)));
        assert_eq!((clock(&first), first.wake), (Some("20:00"), start + 1_000));
        // 同一秒里又有动静：看着没变就不推，也不用重新读
        let again = state.step(start + 700, || unreachable!());
        assert_eq!((clock(&again), again.wake), (None, start + 1_000));
        let next = state.step(start + 1_000, || unreachable!());
        assert_eq!((clock(&next), next.wake), (Some("19:59"), start + 2_000));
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
        assert!(!paused.view.as_ref().unwrap().reading.state.running);
        // 没在计时：隔一分钟才看一眼
        assert_eq!(paused.wake, now + LONGEST_NAP);
    }

    #[test]
    fn midnight_reads_the_new_day() {
        let conn = studying();
        let midnight = ms_at("2026-11-03", 0);
        let mut state = State::default();
        let before = state.step(midnight - 400, || Ok(source(&conn, midnight - 400)));
        assert_eq!(before.wake, midnight);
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
        let again = state.step(start + 100, || Ok(source(&conn, start)));
        assert_eq!(clock(&again), Some("20:00"));
    }

    #[test]
    fn window_appears_once_placed_and_drag_shows_in_the_view() {
        let conn = studying();
        let start = ms_at("2026-11-02", 9);
        let mut state = State::default();
        let step = |state: &mut State| state.step(start, || Ok(source(&conn, start)));
        state.take(Signal::Ready);
        state.stage.see(vec![Screen {
            area: Rect {
                width: 1920.0,
                height: 1040.0,
                ..Rect::default()
            },
            dpr: 1.0,
        }]);
        let unmeasured = step(&mut state);
        assert!(unmeasured.view.is_some() && unmeasured.window.is_none());
        state.take(Signal::Fit(Shape {
            width: 82.0,
            height: 32.0,
            growth: 7.0,
            scale: 100,
        }));
        let placed = step(&mut state);
        assert!(placed.window.is_some() && placed.appear && placed.view.is_none());

        let at = |x, y| Point { x, y };
        state.take(Signal::Press {
            part: Part::Body,
            cursor: at(1850.0, 30.0),
            window: at(1797.0, -4.0),
        });
        state.take(Signal::Drag(at(900.0, 500.0)));
        let dragged = step(&mut state);
        assert!(dragged.window.is_some() && !dragged.appear);
        assert_eq!(dragged.view.unwrap().pose.held, Some(Held::Move));
        // 拖着时每次只动窗口，内容没变就不推
        state.take(Signal::Drag(at(910.0, 500.0)));
        let further = step(&mut state);
        assert!(further.window.is_some() && further.view.is_none());
        let done = state.take(Signal::Release(Part::Body, at(910.0, 500.0)));
        assert!(matches!(done, Some(Done::Moved(_))));
        assert_eq!(step(&mut state).view.unwrap().pose.held, None);
    }
}

//! 主窗口的一生：要看时才建，关到托盘先藏着，过一会儿没再打开就销毁，网页引擎跟着退出，不占内存。
//!
//! 从头建要约半秒，刚关掉又打开的不该等，所以先留着，留多久由设置定（#135）。
//!
//! 看上去和一直藏着一样：销毁前记下窗口在哪、多大，页面停在哪；再打开时还原，画好了才显示。
//! 页面正忙（开着面板、在等后端、正按着计时器拖动）就接着藏，忙完再销毁。
//!
//! 已经销毁的，看得出要打开时（鼠标移到托盘图标上、点了悬浮窗第一下）先建好藏着，点下去就能显示；
//! 过一会儿还没打开就销毁（#131）。

use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;

use serde::Deserialize;
use serde_json::{Value, json};
use tauri::{
    AppHandle, Emitter, Manager, Runtime, WebviewUrl, WebviewWindow, WebviewWindowBuilder, Window,
    WindowEvent,
};

use super::{close_to_tray, material};
use crate::db::Db;
use crate::domain::settings;
use crate::platform::{self, Place};
use crate::{applog, float};

const LABEL: &str = "main";
/// 问页面能不能销毁，页面用命令 `leave_main_window` 回答
const LEAVING_EVENT: &str = "main-leaving";
/// 显示、隐藏（含最小化）时通知页面暂停或恢复渲染
const VISIBILITY_EVENT: &str = "window-visibility";
/// 页面这么多秒没动静就不等了：没画好也显示，没回话也销毁
const PATIENCE: u8 = 5;
/// 提前建好的留这么多秒，没打开就销毁
const KEEP: u8 = 10;
/// 建不起来时重试几次、隔多久。刚销毁又打开，网页引擎可能还没退干净
const RETRIES: u32 = 20;
const RETRY_GAP: Duration = Duration::from_millis(200);

/// 页面停在哪：销毁前由页面交出来，再打开时还给它
#[derive(Debug, Clone, Deserialize)]
pub struct Page {
    /// 哪一页，如 `#/today`
    hash: String,
    /// 页面上的临时状态，内容只有页面自己懂
    kept: Value,
}

struct State {
    phase: Phase,
    page: Option<Page>,
    place: Option<Place>,
    /// 上次告诉页面的：看不看得见
    visible: Option<bool>,
}

static STATE: Mutex<State> = Mutex::new(State {
    phase: Phase::Gone,
    page: None,
    place: None,
    visible: None,
});

/// 只在里面读写状态，不能调窗口：别的线程调窗口要等主线程，主线程又在等这把锁就卡死了
fn state() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// 走到哪一步了
#[derive(Debug, Clone, Copy, PartialEq)]
enum Phase {
    /// 没有窗口
    Gone,
    /// 提前建好藏着，还不知道会不会打开。`painted` 是页面画好了没有，`waited` 是留了几秒
    Warm {
        painted: bool,
        waited: u8,
    },
    /// 要打开了还藏着，等页面画好，等了几秒
    Opening(u8),
    Open,
    /// 关掉了先藏着，还留几秒。空是一直留着
    Kept(Option<i64>),
    /// 不留了，等页面答应销毁，等了几秒
    Leaving(u8),
    /// 正在销毁；`again` 是销毁完马上再打开
    Closing {
        again: bool,
    },
}

/// 接下来要做的事
#[derive(Debug, PartialEq)]
enum Act {
    Build,
    Show,
    Hide,
    /// 画好了先不显示，叫页面停下来
    Rest,
    /// 叫页面接着画，画好了再显示：藏着时画面停在关掉的那一刻，直接显示会先看到旧的读数
    Wake,
    Ask,
    Destroy,
    /// 提前建好的没用上，丢掉。没人动过它，上次记下的位置还算数
    Discard,
}

impl Phase {
    /// 可能要打开了。已经提前建好的，从现在起重新算留多久
    fn warm(&mut self) -> Option<Act> {
        match self {
            Self::Gone => {
                *self = Self::Warm {
                    painted: false,
                    waited: 0,
                };
                Some(Act::Build)
            }
            Self::Warm { waited, .. } => {
                *waited = 0;
                None
            }
            _ => None,
        }
    }

    fn show(&mut self) -> Option<Act> {
        match self {
            Self::Gone => {
                *self = Self::Opening(0);
                Some(Act::Build)
            }
            Self::Warm { painted: false, .. } => {
                *self = Self::Opening(0);
                None
            }
            Self::Opening(_) => None,
            Self::Warm { .. } | Self::Open => {
                *self = Self::Open;
                Some(Act::Show)
            }
            Self::Kept(_) | Self::Leaving(_) => {
                *self = Self::Opening(0);
                Some(Act::Wake)
            }
            Self::Closing { again } => {
                *again = true;
                None
            }
        }
    }

    /// 关掉了，藏着留 `keep` 秒
    fn leave(&mut self, keep: Option<i64>) -> Option<Act> {
        matches!(self, Self::Open | Self::Opening(_)).then(|| {
            *self = Self::Kept(keep);
            Act::Hide
        })
    }

    /// 页面画好了
    fn painted(&mut self) -> Option<Act> {
        match self {
            Self::Warm { painted, .. } => {
                *painted = true;
                Some(Act::Rest)
            }
            Self::Opening(_) => {
                *self = Self::Open;
                Some(Act::Show)
            }
            _ => None,
        }
    }

    /// 页面回话了：还在忙，或者可以销毁
    fn answered(&mut self, busy: bool) -> Option<Act> {
        let Self::Leaving(waited) = self else {
            return None;
        };
        if busy {
            *waited = 0;
            return None;
        }
        *self = Self::Closing { again: false };
        Some(Act::Destroy)
    }

    fn destroyed(&mut self) -> Option<Act> {
        let again = matches!(self, Self::Closing { again: true });
        *self = Self::Gone;
        again.then(|| self.show()).flatten()
    }

    /// 每秒一次。`built` 是窗口建好了没有：开机时很忙，建得慢不算页面没动静
    fn tick(&mut self, built: bool) -> Option<Act> {
        match self {
            _ if !built => None,
            Self::Warm { waited, .. } => {
                *waited += 1;
                (*waited >= KEEP).then(|| {
                    *self = Self::Closing { again: false };
                    Act::Discard
                })
            }
            Self::Opening(waited) => {
                *waited += 1;
                (*waited >= PATIENCE).then(|| self.painted()).flatten()
            }
            Self::Kept(Some(left)) if *left > 0 => {
                *left -= 1;
                None
            }
            Self::Kept(Some(_)) => {
                *self = Self::Leaving(0);
                Some(Act::Ask)
            }
            Self::Leaving(waited) => {
                *waited += 1;
                if *waited >= PATIENCE {
                    return self.answered(false);
                }
                Some(Act::Ask)
            }
            _ => None,
        }
    }
}

/// 打开主窗口，已经开着就提到最前（悬浮窗开着就照旧开着）
pub fn show<R: Runtime>(app: &AppHandle<R>) {
    let act = state().phase.show();
    perform(app, act);
}

/// 可能要打开主窗口了，先建好藏着，真要打开时马上就能显示
pub fn warm<R: Runtime>(app: &AppHandle<R>) {
    let act = state().phase.warm();
    perform(app, act);
}

/// 打开主窗口并翻到某一页，如 `/settings/float`
pub fn show_page<R: Runtime>(app: &AppHandle<R>, path: &str) {
    let hash = format!("#{path}");
    // 窗口还在就直接翻过去；要重新建的话从这一页开始
    if let Some(window) = app.get_webview_window(LABEL) {
        let _ = window.eval(format!("location.hash = {}", json!(hash)));
    }
    state().page = Some(Page {
        hash,
        kept: json!({}),
    });
    show(app);
}

/// 收起主窗口：马上藏起来，留一会儿再销毁
pub fn leave<R: Runtime>(app: &AppHandle<R>) {
    let keep = keep(app);
    let act = state().phase.leave(keep);
    perform(app, act);
}

/// 关掉后留几秒，空是一直留着。读不到设置就不留
fn keep<R: Runtime>(app: &AppHandle<R>) -> Option<i64> {
    app.try_state::<Db>()
        .and_then(|db| db.with(|conn| settings::get(conn)).ok())
        .map_or(Some(0), |settings| settings.keep_minutes)
        .map(|minutes| minutes * 60)
}

/// 页面画好了，要打开的显示出来
pub fn painted<R: Runtime>(app: &AppHandle<R>) {
    let act = state().phase.painted();
    perform(app, act);
}

/// 问能不能销毁，页面的回答：忙着就是 `None`，不忙就交出停在哪
pub fn answered<R: Runtime>(app: &AppHandle<R>, page: Option<Page>) {
    let act = {
        let mut state = state();
        let act = state.phase.answered(page.is_none());
        if act.is_some() {
            state.page = page;
        }
        act
    };
    perform(app, act);
}

/// 监视线程每秒调用一次：留够了没有，页面忙完没有；等太久就不等了
pub fn tick<R: Runtime>(app: &AppHandle<R>) {
    let built = app.get_webview_window(LABEL).is_some();
    let act = state().phase.tick(built);
    perform(app, act);
}

pub fn on_event<R: Runtime>(window: &Window<R>, event: &WindowEvent) {
    let app = window.app_handle();
    match event {
        WindowEvent::CloseRequested { api, .. } => {
            api.prevent_close();
            leave(app);
            if close_to_tray(app) {
                float::main_window_left(app);
            }
        }
        WindowEvent::Resized(_) => {
            let minimized = window.is_minimized().unwrap_or(false);
            tell_visible(app, !minimized && window.is_visible().unwrap_or(false));
            if minimized {
                float::main_window_left(app);
            }
        }
        WindowEvent::Destroyed => {
            let act = {
                let mut state = state();
                state.visible = None;
                state.phase.destroyed()
            };
            perform(app, act);
        }
        _ => {}
    }
}

fn perform<R: Runtime>(app: &AppHandle<R>, act: Option<Act>) {
    let Some(act) = act else { return };
    if act == Act::Build {
        // 在窗口事件里直接建窗口可能卡死，也要等得起重试，单开一个线程
        let app = app.clone();
        thread::spawn(move || build(&app));
        return;
    }
    let Some(window) = app.get_webview_window(LABEL) else {
        return;
    };
    match act {
        Act::Build => {}
        Act::Show => {
            let _ = window.unminimize();
            let _ = window.show();
            let _ = window.set_focus();
            tell_visible(app, true);
        }
        Act::Hide => {
            let _ = window.hide();
            tell_visible(app, false);
            platform::save_memory(&window, true);
        }
        Act::Rest => tell_visible(app, false),
        Act::Wake => {
            platform::save_memory(&window, false);
            tell_visible(app, true);
        }
        Act::Ask => ask(app),
        Act::Destroy => {
            let place = platform::place_of(&window);
            state().place = place;
            let _ = window.destroy();
        }
        Act::Discard => {
            let _ = window.destroy();
        }
    }
}

fn ask<R: Runtime>(app: &AppHandle<R>) {
    let _ = app.emit_to(LABEL, LEAVING_EVENT, ());
}

/// 看不看得见真的变了才告诉页面，拖动缩放时不会一直发
fn tell_visible<R: Runtime>(app: &AppHandle<R>, visible: bool) {
    if state().visible.replace(visible) != Some(visible) {
        let _ = app.emit_to(LABEL, VISIBILITY_EVENT, visible);
    }
}

fn build<R: Runtime>(app: &AppHandle<R>) {
    let (page, place) = {
        let state = state();
        (state.page.clone(), state.place)
    };
    for _ in 0..RETRIES {
        match create(app, page.as_ref()) {
            Ok(window) => {
                if let Some(place) = place {
                    platform::put_back(&window, place);
                }
                material::sync(app);
                return;
            }
            Err(err) => applog::write(&format!("打不开主窗口：{err}")),
        }
        thread::sleep(RETRY_GAP);
    }
    state().phase = Phase::Gone;
}

/// 按配置建主窗口，先藏着
fn create<R: Runtime>(app: &AppHandle<R>, page: Option<&Page>) -> tauri::Result<WebviewWindow<R>> {
    let windows = &app.config().app.windows;
    let config = windows.iter().find(|window| window.label == LABEL);
    let mut config = config.ok_or(tauri::Error::WindowNotFound)?.clone();
    // 网页建好时会要键盘焦点，藏着也要，正在别处打的字就断了。显示的时候再给它
    config.focus = false;
    if let Some(page) = page {
        config.url = WebviewUrl::App(format!("index.html{}", page.hash).into());
    }
    let mut builder = WebviewWindowBuilder::from_config(app, &config)?;
    if let Some(page) = page {
        builder = builder.initialization_script(format!("window.__LEARNIS_KEPT__ = {}", page.kept));
    }
    builder.build()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 关掉了，留的时间也过了，正在问页面
    fn leaving() -> Phase {
        let mut phase = Phase::Open;
        assert_eq!(phase.leave(Some(0)), Some(Act::Hide));
        assert_eq!(phase.tick(true), Some(Act::Ask));
        phase
    }

    #[test]
    fn opens_when_painted_and_goes_away_when_the_page_agrees() {
        let mut phase = Phase::Gone;
        assert_eq!(phase.show(), Some(Act::Build));
        // 还没画好时再点一次：不重复建
        assert_eq!(phase.show(), None);
        assert_eq!(phase.painted(), Some(Act::Show));
        assert_eq!(phase.show(), Some(Act::Show));
        assert_eq!(phase.leave(Some(0)), Some(Act::Hide));
        assert_eq!(phase.tick(true), Some(Act::Ask));
        assert_eq!(phase.answered(false), Some(Act::Destroy));
        assert_eq!(phase.destroyed(), None);
        assert_eq!(phase, Phase::Gone);
    }

    #[test]
    fn a_closed_window_is_kept_for_a_while() {
        let mut phase = Phase::Open;
        phase.leave(Some(600));
        assert!((0..600).all(|_| phase.tick(true).is_none()));
        assert_eq!(phase.tick(true), Some(Act::Ask));

        let mut phase = Phase::Open;
        phase.leave(None);
        assert!((0..100_000).all(|_| phase.tick(true).is_none()));
    }

    #[test]
    fn a_kept_window_shows_once_repainted() {
        let mut phase = Phase::Open;
        phase.leave(Some(600));
        assert_eq!(phase.show(), Some(Act::Wake));
        // 等画好时再点一次：不会先露出旧画面
        assert_eq!(phase.show(), None);
        assert_eq!(phase.painted(), Some(Act::Show));
        assert_eq!(phase, Phase::Open);

        // 页面没动静也不一直等
        phase.leave(Some(600));
        phase.show();
        let acts: Vec<_> = (0..PATIENCE).filter_map(|_| phase.tick(true)).collect();
        assert_eq!(acts, [Act::Show]);
    }

    #[test]
    fn a_busy_page_stays_until_it_is_done() {
        let mut phase = leaving();
        for _ in 0..PATIENCE * 3 {
            assert_eq!(phase.answered(true), None);
            assert_eq!(phase.tick(true), Some(Act::Ask));
        }
        assert_eq!(phase.answered(false), Some(Act::Destroy));
    }

    #[test]
    fn a_silent_page_is_not_waited_for() {
        let mut phase = leaving();
        let acts: Vec<_> = (0..PATIENCE).filter_map(|_| phase.tick(true)).collect();
        assert_eq!(acts.last(), Some(&Act::Destroy));
        phase.destroyed();

        phase.show();
        // 窗口还没建好，这几秒不算
        assert!((0..PATIENCE * 3).all(|_| phase.tick(false).is_none()));
        let acts: Vec<_> = (0..PATIENCE).filter_map(|_| phase.tick(true)).collect();
        assert_eq!(acts, [Act::Show]);
        // 之后才画好：已经显示了，不再提到最前
        assert_eq!(phase.painted(), None);
    }

    #[test]
    fn a_warm_window_shows_at_once() {
        let mut phase = Phase::Gone;
        assert_eq!(phase.warm(), Some(Act::Build));
        // 鼠标还在图标上动：不重复建
        assert_eq!(phase.warm(), None);
        assert_eq!(phase.painted(), Some(Act::Rest));
        assert_eq!(phase.show(), Some(Act::Show));
        assert_eq!(phase, Phase::Open);
        // 开着的时候鼠标再经过，什么都不做
        assert_eq!(phase.warm(), None);
        assert_eq!(phase, Phase::Open);
    }

    #[test]
    fn a_click_before_the_page_is_painted_shows_it_once_painted() {
        let mut phase = Phase::Gone;
        phase.warm();
        assert_eq!(phase.show(), None);
        assert_eq!(phase.painted(), Some(Act::Show));
        assert_eq!(phase, Phase::Open);
    }

    #[test]
    fn a_warm_window_nobody_opens_is_discarded() {
        let mut phase = Phase::Gone;
        phase.warm();
        // 窗口还没建好，这几秒不算
        assert!((0..KEEP * 2).all(|_| phase.tick(false).is_none()));
        phase.painted();
        assert!((1..KEEP).all(|_| phase.tick(true).is_none()));
        // 鼠标又过来了：重新算
        phase.warm();
        assert!((1..KEEP).all(|_| phase.tick(true).is_none()));
        assert_eq!(phase.tick(true), Some(Act::Discard));
        // 正在丢掉时点了打开：丢完重新建
        assert_eq!(phase.show(), None);
        assert_eq!(phase.destroyed(), Some(Act::Build));
        assert_eq!(phase, Phase::Opening(0));
    }

    #[test]
    fn warming_does_not_disturb_a_window_on_its_way_out() {
        let mut phase = Phase::Open;
        phase.leave(Some(1));
        assert_eq!(phase.warm(), None);
        assert_eq!(phase.tick(true), None);
        assert_eq!(phase.tick(true), Some(Act::Ask));
        assert_eq!(phase.warm(), None);
        assert_eq!(phase.answered(false), Some(Act::Destroy));
        assert_eq!(phase.warm(), None);
        assert_eq!(phase.destroyed(), None);
        assert_eq!(phase, Phase::Gone);
    }

    #[test]
    fn opening_again_wins_over_leaving() {
        let mut phase = leaving();
        assert_eq!(phase.show(), Some(Act::Wake));
        // 页面的回答来晚了：又要打开了，不能销毁
        assert_eq!(phase.answered(false), None);
        assert_eq!(phase.painted(), Some(Act::Show));

        let mut phase = leaving();
        phase.answered(false);
        assert_eq!(phase.show(), None);
        assert_eq!(phase.destroyed(), Some(Act::Build));
        assert_eq!(phase, Phase::Opening(0));
    }
}

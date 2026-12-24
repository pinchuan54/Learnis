//! 原生的悬浮窗画面：样子由皮肤播放器（`skin`）算，窗口和鼠标由 `platform::FloatWindow` 管，
//! 这里把两边接起来，再画皮肤以外的：拖角、不用时变淡、出现动画。和网页画面（`src/float.ts`）做同样的事，数值也一样。
//!
//! 自己占一个线程，没有动静也没有动画时睡着。

use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::thread;

use tauri::{AppHandle, Runtime};

use super::content::View;
use super::feed::{self, Signal, Step};
use super::grip::Grip;
use super::placement::{Edge, Placement, Point, Size};
use super::rest::Rest;
use super::stage::{Held, Part, Pose};
use crate::desktop::{self, main_window};
use crate::platform::{self, Cursor, Fallible, FloatEvent, FloatWindow, Glance, Waker};
use crate::skin::draw::Round;
use crate::skin::format::Tap;
use crate::skin::motion::{Curve, Timing, Track};
use crate::skin::{self, Player};

/// 鼠标停这么久（秒）才展开，单纯掠过不触发
const HOVER: f64 = 0.12;
/// 按住 Ctrl 滚动滚轮，一格变多少（百分比）
const ZOOM_STEP: i64 = 5;

const EASE: Curve = Curve([0.25, 0.1, 0.25, 1.0]);
/// 出现时从 0.6 倍弹到原大
const APPEAR: Timing = timing(0.38, Curve([0.32, 1.28, 0.5, 1.0]), 0.0);
/// 不用时过一会儿变淡，鼠标停上来马上变回去
const FADE: Timing = timing(0.5, EASE, 1.2);
const WAKE: Timing = timing(0.5, EASE, 0.0);
const GRIP: Timing = timing(0.25, EASE, 0.0);
/// 换了贴的边，放大的中心慢慢移过去
const PIVOT: Timing = timing(0.34, EASE, 0.0);

const fn timing(seconds: f64, curve: Curve, delay: f64) -> Timing {
    Timing {
        seconds,
        curve,
        delay,
    }
}

/// 开着的原生画面。丢掉就关窗口、释放内存
pub struct Native {
    steps: Option<Sender<Step>>,
    waker: Waker,
}

impl Native {
    /// 建好窗口才返回；系统不支持时返回原因
    pub fn open<R: Runtime>(app: &AppHandle<R>) -> Result<Self, String> {
        let (steps, inbox) = mpsc::channel();
        let (sender, opened) = mpsc::channel();
        let app = app.clone();
        let run = move || match FloatWindow::new() {
            Ok(window) => {
                let _ = sender.send(Ok(window.waker()));
                Runner::new(app, window).run(&inbox);
            }
            Err(err) => drop(sender.send(Err(err.to_string()))),
        };
        let started = thread::Builder::new().name("float".into()).spawn(run);
        started.map_err(|err| err.to_string())?;
        let waker = opened.recv().map_err(|err| err.to_string())??;
        Ok(Self {
            steps: Some(steps),
            waker,
        })
    }

    pub fn send(&self, step: Step) {
        if let Some(steps) = &self.steps {
            let _ = steps.send(step);
            self.waker.wake();
        }
    }
}

impl Drop for Native {
    fn drop(&mut self) {
        self.steps = None;
        self.waker.wake();
    }
}

/// 跑在自己线程里的那一半
struct Runner<R: Runtime> {
    app: AppHandle<R>,
    window: FloatWindow,
    /// 系统设了减弱动画
    calm: bool,
    /// 收到第一份内容才有
    scene: Option<Scene>,
    mouse: Mouse,
    /// 拖角多清楚、整个多淡、出现动画走到几成
    grip: Track,
    fade: Track,
    appear: Track,
}

/// 正在显示的内容，和上一帧画完时各个部件在哪
struct Scene {
    view: View,
    player: Player,
    /// 展开时多大，报给后端摆窗口的
    size: skin::Size,
    /// 悬停放大的中心：横、竖各是占宽高的几成，再加几个逻辑像素
    pivot: Track,
    body: Round,
    taps: Vec<(Tap, Round)>,
    /// 能按的时候才有
    grip: Option<Grip>,
}

#[derive(Default)]
struct Mouse {
    /// 在上面时在窗口的哪里
    at: Option<[f32; 2]>,
    /// 到这个时刻展开
    due: Option<f64>,
    open: bool,
    /// 按着；是双击的第二下时为真
    press: Option<bool>,
    rest: Rest,
}

impl<R: Runtime> Runner<R> {
    fn new(app: AppHandle<R>, window: FloatWindow) -> Self {
        Self {
            app,
            window,
            calm: platform::calm(),
            scene: None,
            mouse: Mouse::default(),
            grip: Track::still(vec![0.0]),
            fade: Track::still(vec![1.0]),
            appear: Track::still(vec![0.0]),
        }
    }

    fn run(mut self, inbox: &Receiver<Step>) {
        self.send(Signal::Dark(platform::dark()));
        self.send(Signal::Ready);
        let mut until = f64::INFINITY;
        loop {
            let events = self.window.wait(until);
            // 画一次系统就会发来一条消息，被它叫醒时不能再画，不然停不下来
            let mut stale = !events.is_empty() || until <= self.window.now();
            for event in events {
                self.on(event);
            }
            loop {
                match inbox.try_recv() {
                    Ok(step) => self.take(step),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => return,
                }
                stale = true;
            }
            if !stale {
                continue;
            }
            // 系统的合成器重启过：重来一次还不行就换网页的
            let drawn = self
                .draw()
                .or_else(|_| self.window.renew().and_then(|()| self.draw()));
            until = match drawn {
                Ok(until) => until,
                Err(err) => return super::face::fall_back(&self.app, &err.to_string()),
            };
        }
    }

    fn send(&self, signal: Signal) {
        feed::send(&self.app, signal);
    }

    /// 后端算好的一步：窗口摆在哪、画什么
    fn take(&mut self, step: Step) {
        if let Some(to) = step.window {
            let whole = |value: f64| value as i32;
            self.window.put(
                (whole(to.x), whole(to.y)),
                (whole(to.width), whole(to.height)),
            );
        }
        if let Some(view) = step.view {
            self.show(view);
        }
        if step.appear {
            // 先画好第一帧再显示，不会先露出一个空窗口
            let _ = self.draw();
            self.window.show();
            let now = self.window.now();
            glide(&mut self.appear, vec![1.0], APPEAR, self.calm, now);
        }
    }

    fn show(&mut self, view: View) {
        let now = self.window.now();
        let known = self.scene.take();
        let mut scene = match known.filter(|scene| scene.view.look.skin == view.look.skin) {
            Some(scene) => scene,
            None => match self.scene(&view) {
                Some(scene) => scene,
                None => return,
            },
        };
        let player = &mut scene.player;
        player.dark(view.look.dark, now);
        for (name, value) in &view.look.options {
            player.set(name, &skin::text(value), now);
        }
        // 真的拖起来了，按钮就不再是按下的样子
        if view.pose.held.is_some() {
            player.set("pressed", "false", now);
        }
        player.update(view.reading.clone(), now);

        let size = player.size(&[("open", "true"), ("pressed", "false")]);
        let fit = size != scene.size;
        (scene.size, scene.view) = (size, view);
        let pivot = scene.pivot();
        glide(&mut scene.pivot, pivot, PIVOT, self.calm, now);
        self.scene = Some(scene);
        if fit {
            self.send(Signal::Fit(Size {
                width: f64::from(size.width),
                height: f64::from(size.height),
            }));
        }
    }

    /// 换了皮肤：从头开始
    fn scene(&self, view: &View) -> Option<Scene> {
        let skin = skin::named(view.look.skin)?;
        let mut player = Player::new(
            skin,
            view.look.dark,
            self.calm,
            self.window.fonts(),
            skin::View::default(),
        );
        player.set("open", on(self.mouse.open), 0.0);
        Some(Scene {
            view: view.clone(),
            player,
            size: skin::Size::default(),
            pivot: Track::still(Vec::new()),
            body: Round::default(),
            taps: Vec::new(),
            grip: None,
        })
    }

    /* ---------- 鼠标 ---------- */

    fn on(&mut self, event: FloatEvent) {
        let now = self.window.now();
        match event {
            FloatEvent::Move(at) => {
                if self.mouse.at.replace(at).is_none() {
                    self.mouse.due = Some(now + HOVER);
                }
                if self.mouse.press.is_some() {
                    self.with_cursor(Signal::Drag);
                } else if let Some(cursor) = cursor() {
                    self.mouse.rest.moved(cursor, self.window.dpr(), now);
                }
            }
            FloatEvent::Leave => {
                // 按着时出去了不算离开，松手再看
                if self.mouse.press.is_none() {
                    self.leave(now);
                }
            }
            FloatEvent::Down { at, twice } => {
                let part = self.part(at);
                self.mouse.at = Some(at);
                self.mouse.press = Some(twice && part == Part::Body);
                self.mouse.rest.pressed(cursor());
                self.set("pressed", part == Part::Toggle, now);
                let (x, y) = self.window.at();
                self.send(Signal::Press {
                    part,
                    cursor: Point {
                        x: x + f64::from(at[0]),
                        y: y + f64::from(at[1]),
                    },
                    window: Point { x, y },
                });
            }
            FloatEvent::Up(at) => self.release(Some(self.part(at)), at, now),
            // 鼠标被别的程序抢走，不算点击
            FloatEvent::Lost => {
                if let Some(at) = self.mouse.at {
                    self.release(None, at, now);
                }
            }
            FloatEvent::Menu => self.leave_to(|app| {
                if let Err(err) = super::show_menu(app) {
                    eprintln!("{err}");
                }
            }),
            FloatEvent::Click => self.leave_to(|app| desktop::switch_timer(app, true)),
            FloatEvent::Zoom(by) => self.leave_to(move |app| super::zoom(app, by * ZOOM_STEP)),
            FloatEvent::Rescaled(dpr) => self.send(Signal::Rescaled(dpr)),
            FloatEvent::System => {
                let calm = platform::calm();
                if calm != self.calm {
                    self.calm = calm;
                    if let Some(scene) = self.scene.take() {
                        self.show(scene.view);
                    }
                }
                self.send(Signal::Dark(platform::dark()));
                self.send(Signal::Changed);
            }
            FloatEvent::Awake => {
                let _ = self.window.renew();
                self.send(Signal::Changed);
            }
        }
    }

    /// `part` 是在哪里松的手
    fn release(&mut self, part: Option<Part>, at: [f32; 2], now: f64) {
        let Some(twice) = self.mouse.press.take() else {
            return;
        };
        let dragged = self
            .scene
            .as_ref()
            .is_some_and(|scene| scene.view.pose.held.is_some());
        self.set("pressed", false, now);
        self.mouse.rest.pressed(cursor());
        self.with_cursor(|cursor| Signal::Release(part.unwrap_or(Part::Body), cursor));
        if !self.touches(at) {
            self.leave(now);
        }
        if !dragged && part == Some(Part::Body) {
            // 没等停稳就点的，点第一下时先建好。还不知道是不是双击
            self.leave_to(if twice {
                main_window::show
            } else {
                main_window::warm
            });
        }
    }

    /// 要花时间的事不在这个线程里做，画面不能停
    fn leave_to(&self, act: impl FnOnce(&AppHandle<R>) + Send + 'static) {
        let app = self.app.clone();
        thread::spawn(move || act(&app));
    }

    fn leave(&mut self, now: f64) {
        (self.mouse.at, self.mouse.due) = (None, None);
        self.mouse.rest = Rest::default();
        self.open(false, now);
    }

    fn open(&mut self, open: bool, now: f64) {
        self.mouse.open = open;
        self.set("open", open, now);
    }

    fn set(&mut self, name: &str, on: bool, now: f64) {
        if let Some(scene) = &mut self.scene {
            scene.player.set(name, self::on(on), now);
        }
    }

    /// 鼠标现在在哪：以处理的这一刻为准，拖动时跟手
    fn with_cursor(&self, signal: impl FnOnce(Point) -> Signal) {
        if let Some(cursor) = cursor() {
            self.send(signal(cursor));
        }
    }

    fn part(&self, at: [f32; 2]) -> Part {
        let Some(scene) = &self.scene else {
            return Part::Body;
        };
        if scene.taps.iter().any(|(_, round)| round.has(at)) {
            Part::Toggle
        } else if scene.grip.is_some_and(|grip| grip.has(at)) {
            Part::Grip
        } else {
            Part::Body
        }
    }

    fn touches(&self, at: [f32; 2]) -> bool {
        self.scene
            .as_ref()
            .is_some_and(|scene| scene.body.has(at) || scene.grip.is_some_and(|grip| grip.has(at)))
    }

    /* ---------- 画 ---------- */

    /// 画这一刻，返回能用到什么时候
    fn draw(&mut self) -> Fallible<f64> {
        let now = self.window.now();
        if self.mouse.due.is_some_and(|due| due <= now) {
            self.mouse.due = None;
            self.open(true, now);
        }
        let over = self.mouse.at.map(|at| self.part(at));
        // 停稳了多半要双击，先把主窗口建好藏着（#131）。停在按钮、拖角上的不算。
        // 网页画面没有这一步：它开着时网页进程本来就在，不提前建也快
        if self.mouse.rest.settled(now) && over == Some(Part::Body) {
            self.leave_to(main_window::warm);
        }
        let Some(scene) = &mut self.scene else {
            return Ok(f64::INFINITY);
        };
        let (look, held) = (&scene.view.look, scene.view.pose.held);

        let dpr = self.window.dpr();
        let (dock, at) = scene.dock(self.window.size(), dpr);
        let pivot = scene.pivot.at(now);
        scene.player.place(skin::View {
            k: (dpr * look.scale as f64 / 100.0) as f32,
            dock,
            at,
            pivot: [[pivot[0], pivot[1]], [pivot[2], pivot[3]]],
        });
        let frame = scene.player.frame(now);
        (scene.body, scene.taps) = (frame.body, frame.taps);

        // 拖角：鼠标停上来才淡淡出现，指到弧上或拖着时变清楚
        let clear = match (held, over) {
            _ if !look.grip => 0.0,
            (Some(Held::Resize), _) => 0.9,
            (_, Some(Part::Grip)) if self.mouse.open => 0.9,
            _ if self.mouse.open => 0.4,
            _ => 0.0,
        };
        glide(&mut self.grip, vec![clear], GRIP, self.calm, now);
        let grip = Grip::new(&scene.body, scene.size.radius, scene.view.pose);
        scene.grip = (clear > 0.0).then_some(grip);
        let mut pieces = frame.pieces;
        let clear = self.grip.at(now)[0];
        if clear > 0.0 {
            pieces.push(grip.draw(look.dark, clear));
        }

        // 不用时变淡
        let using = self.mouse.at.is_some() || held == Some(Held::Move);
        let (fade, by) = if look.dim && !using {
            (0.5, FADE)
        } else {
            (1.0, WAKE)
        };
        let (appear, rect) = (self.appear.at(now)[0], scene.body.rect);
        if appear > 0.0 {
            glide(&mut self.fade, vec![fade], by, self.calm, now);
        } else {
            // 还没露面：一出现就是该有的深浅
            self.fade = Track::still(vec![fade]);
        }
        let glance = Glance {
            opacity: self.fade.at(now)[0] * appear.min(1.0),
            scale: 0.6 + 0.4 * appear,
            center: [rect.x + rect.w / 2.0, rect.y + rect.h / 2.0],
        };
        let cursor = match (held, over) {
            (Some(Held::Move), _) => Cursor::Grabbing,
            (Some(Held::Resize), _) | (None, Some(Part::Grip)) => grip.cursor(),
            _ => Cursor::Arrow,
        };
        let corner = scene.grip.map_or(Vec::new(), |grip| grip.outline());
        self.window.touchable(&scene.body, &corner);
        if let Some((_, button)) = scene.taps.first() {
            let reading = &scene.view.reading;
            let name = if reading.state.running {
                "暂停计时"
            } else {
                "开始计时"
            };
            self.window
                .describe(&reading.texts.clock, name, button.rect);
        }
        self.window.cursor(cursor);
        self.window.draw(pieces, glance, now)?;

        let tracks = [&self.grip, &self.fade, &self.appear, &scene.pivot];
        let next = tracks.into_iter().map(|track| track.until(now));
        let due = self.mouse.due.into_iter().chain(self.mouse.rest.due());
        Ok(next.chain(due).fold(frame.until, f64::min))
    }
}

/// 鼠标在屏幕的哪里
fn cursor() -> Option<Point> {
    platform::mouse().map(|(x, y)| Point { x, y })
}

/// 从现在的样子过渡到 `to`。减弱动画时直接换
fn glide(track: &mut Track, to: Vec<f32>, by: Timing, calm: bool, now: f64) {
    let seconds = if calm { 0.0 } else { by.seconds };
    track.go(to, Timing { seconds, ..by }, now);
}

fn on(on: bool) -> &'static str {
    if on { "true" } else { "false" }
}

impl Scene {
    /// 哪个角不动，在窗口的哪里。没贴边的方向在正中间，两边各长一半
    fn dock(&self, (width, height): (f64, f64), dpr: f64) -> ([f32; 2], [f32; 2]) {
        let Pose { ax, ay, .. } = self.view.pose;
        let placement = Placement {
            ax,
            ay,
            ..Placement::default()
        };
        // 大小为 0 的形状摆在哪，不动的点就在哪
        let at = placement.shape_in(Size { width, height }, Size::default(), dpr);
        let part = |edge| match edge {
            Some(Edge::Start) => 0.0,
            Some(Edge::End) => 1.0,
            None => 0.5,
        };
        ([part(ax), part(ay)], [at.x as f32, at.y as f32])
    }

    /// 悬停放大的中心。贴边时在贴着的那个圆角的弧上，贴边的一侧不会跑出去
    fn pivot(&self) -> Vec<f32> {
        let inset = self.size.inset();
        let axis = |edge| match edge {
            Some(Edge::Start) => [0.0, inset],
            Some(Edge::End) => [1.0, -inset],
            None => [0.5, 0.0],
        };
        [axis(self.view.pose.ax), axis(self.view.pose.ay)].concat()
    }
}

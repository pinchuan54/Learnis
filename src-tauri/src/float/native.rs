//! 原生的悬浮窗画面：样子由皮肤播放器（`skin`）算，窗口和鼠标由 `platform::FloatWindow` 管，
//! 这里把两边接起来，再画皮肤以外的：拖角、不用时变淡、出现动画。和网页画面（`src/float.ts`）做同样的事，数值也一样。
//!
//! 自己占一个线程，没有动静也没有动画时睡着。

use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::thread;

use tauri::{AppHandle, Runtime};

use super::content::{View, name};
use super::feed::{self, Signal, Step};
use super::placement::{Edge, PAD, Point, Size};
use super::stage::{Held, Part};
use crate::desktop::main_window;
use crate::platform::{self, Cursor, Fallible, FloatEvent, FloatWindow, Glance, Waker};
use crate::skin::draw::{Draw, Group, Mask, Piece, Round};
use crate::skin::format::Tap;
use crate::skin::look::Rgba;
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

/// 拖角的颜色：浅色、深色
const GRIP_COLOR: [Rgba; 2] = [
    [134.0 / 255.0, 134.0 / 255.0, 139.0 / 255.0, 1.0],
    [142.0 / 255.0, 142.0 / 255.0, 147.0 / 255.0, 1.0],
];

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
    corner: Vec<[f32; 2]>,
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
        for (name, value) in view.look.options.each() {
            player.set(name, &value, now);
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
        let skin = skin::named(&name(view.look.skin))?;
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
            corner: Vec::new(),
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
            FloatEvent::Up(at) => self.release(at, now),
            FloatEvent::Lost => {
                if let Some(at) = self.mouse.at {
                    self.release(at, now);
                }
            }
            FloatEvent::Menu => self.leave_to(|app| {
                if let Err(err) = super::show_menu(app) {
                    eprintln!("{err}");
                }
            }),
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

    fn release(&mut self, at: [f32; 2], now: f64) {
        let Some(twice) = self.mouse.press.take() else {
            return;
        };
        let part = self.part(at);
        let dragged = self
            .scene
            .as_ref()
            .is_some_and(|scene| scene.view.pose.held.is_some());
        self.set("pressed", false, now);
        self.with_cursor(|cursor| Signal::Release(part, cursor));
        if !self.touches(at) {
            self.leave(now);
        }
        if twice && !dragged && part == Part::Body {
            self.leave_to(main_window::show);
        }
    }

    /// 要花时间的事不在这个线程里做，画面不能停
    fn leave_to(&self, act: impl FnOnce(&AppHandle<R>) + Send + 'static) {
        let app = self.app.clone();
        thread::spawn(move || act(&app));
    }

    fn leave(&mut self, now: f64) {
        (self.mouse.at, self.mouse.due) = (None, None);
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
        if let Some((x, y)) = platform::mouse() {
            self.send(signal(Point { x, y }));
        }
    }

    fn part(&self, at: [f32; 2]) -> Part {
        let Some(scene) = &self.scene else {
            return Part::Body;
        };
        if scene.taps.iter().any(|(_, round)| round.has(at)) {
            Part::Toggle
        } else if inside(&scene.corner, at) && !scene.body.has(at) {
            Part::Grip
        } else {
            Part::Body
        }
    }

    fn touches(&self, at: [f32; 2]) -> bool {
        let on = |scene: &Scene| scene.body.has(at) || inside(&scene.corner, at);
        self.scene.as_ref().is_some_and(on)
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
        scene.corner = if clear > 0.0 {
            scene.arc()
        } else {
            Vec::new()
        };
        let mut pieces = frame.pieces;
        pieces.extend(scene.grip(self.grip.at(now)[0]));

        // 不用时变淡
        let using = self.mouse.at.is_some() || held == Some(Held::Move);
        let (fade, by) = if look.dim && !using {
            (0.5, FADE)
        } else {
            (1.0, WAKE)
        };
        glide(&mut self.fade, vec![fade], by, self.calm, now);
        let (appear, rect) = (self.appear.at(now)[0], scene.body.rect);
        let glance = Glance {
            opacity: self.fade.at(now)[0] * appear.min(1.0),
            scale: 0.6 + 0.4 * appear,
            center: [rect.x + rect.w / 2.0, rect.y + rect.h / 2.0],
        };
        let cursor = match (held, over) {
            (Some(Held::Move), _) => Cursor::Grabbing,
            (Some(Held::Resize), _) | (None, Some(Part::Grip)) => scene.slant(),
            _ => Cursor::Arrow,
        };
        self.window.touchable(&scene.body, &scene.corner);
        self.window.cursor(cursor);
        self.window.draw(pieces, glance, now)?;

        let tracks = [&self.grip, &self.fade, &self.appear, &scene.pivot];
        let next = tracks.into_iter().map(|track| track.until(now));
        Ok(next.chain(self.mouse.due).fold(frame.until, f64::min))
    }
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
        let axis = |edge, len: f64, before: f64, after: f64| match edge {
            Some(Edge::Start) => (0.0, before * dpr),
            Some(Edge::End) => (1.0, len - after * dpr),
            None => (0.5, (len + (before - after) * dpr) / 2.0),
        };
        let pose = self.view.pose;
        let x = axis(pose.ax, width, PAD.left, PAD.right);
        let y = axis(pose.ay, height, PAD.top, PAD.bottom);
        ([x.0, y.0], [x.1 as f32, y.1 as f32])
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

    /// 拖角在哪个方向：贴着的角的对面，没贴边时在右下
    fn side(&self) -> [f32; 2] {
        let sign = |edge| if edge == Some(Edge::End) { -1.0 } else { 1.0 };
        [sign(self.view.pose.ax), sign(self.view.pose.ay)]
    }

    fn slant(&self) -> Cursor {
        let [x, y] = self.side();
        if x == y { Cursor::Falling } else { Cursor::Rising }
    }

    /// 那个圆角的圆心、半径，和现在一个逻辑像素多大
    fn round(&self) -> ([f32; 2], f32, f32) {
        let (r, [x, y]) = (self.body.rect, self.side());
        let radius = self.body.radii[0][0];
        let k = if self.size.radius > 0.0 {
            radius / self.size.radius
        } else {
            1.0
        };
        let center = [
            if x > 0.0 { r.right() - radius } else { r.x + radius },
            if y > 0.0 { r.bottom() - radius } else { r.y + radius },
        ];
        (center, radius, k)
    }

    /// 贴着悬浮窗圆角的外沿画一小段弧（同心、隔 2px），两头渐隐
    fn grip(&self, clear: f32) -> Option<Piece> {
        if clear <= 0.0 {
            return None;
        }
        let ([cx, cy], radius, k) = self.round();
        let [x, y] = self.side();
        let color = GRIP_COLOR[usize::from(self.view.look.dark)];
        // 右下是第 0.25 ~ 0.5 圈
        let from = match (x > 0.0, y > 0.0) {
            (true, false) => 0.0,
            (true, true) => 0.25,
            (false, true) => 0.5,
            (false, false) => 0.75,
        };
        let arc = Draw::Arc {
            center: [cx, cy],
            radius: radius + 3.0 * k,
            thick: 2.0 * k,
            span: [from, from + 0.25],
            round: false,
            color,
        };
        // 沿着弧的方向：一头是 0，另一头是 1，中间三成最清楚
        let (r, along) = (radius + 4.0 * k, [x, -y]);
        let zero = (cx * along[0] + cy * along[1]) - r;
        let ramp = |from: f32, to: f32| Mask::Ramp {
            along,
            from: zero + from * 2.0 * r,
            to: zero + to * 2.0 * r,
        };
        Some(Piece::Picture(vec![Draw::Group(Group {
            masks: vec![ramp(0.2, 0.4), ramp(0.8, 0.6)],
            opacity: clear,
            kids: vec![arc],
            ..Group::default()
        })]))
    }

    /// 拖角能按的地方：看得见的那段弧，圆角外沿往外 4px 宽、20° ~ 70°
    fn arc(&self) -> Vec<[f32; 2]> {
        let ([cx, cy], radius, k) = self.round();
        let [x, y] = self.side();
        let at = |r: f32, step: i32| {
            let angle = (20.0 + 5.0 * step as f32).to_radians();
            [cx + x * r * angle.cos(), cy + y * r * angle.sin()]
        };
        let out = (0..=10).map(|step| at(radius + 4.0 * k, step));
        let back = (0..=10).rev().map(|step| at(radius, step));
        out.chain(back).collect()
    }
}

/// 点在不在多边形里
fn inside(points: &[[f32; 2]], [x, y]: [f32; 2]) -> bool {
    let next = points.iter().cycle().skip(1);
    let crossed = points.iter().zip(next).filter(|([ax, ay], [bx, by])| {
        (*ay > y) != (*by > y) && x < (bx - ax) * (y - ay) / (by - ay) + ax
    });
    crossed.count() % 2 == 1
}

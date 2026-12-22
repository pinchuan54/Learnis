//! 皮肤播放器里和平台无关的部分：读皮肤、算每一层这一刻的样子、画成像素。
//!
//! 用法：`Player::new` → `update` 喂读数、`set` 改状态 → `frame` 拿画面。时间由外面给（秒，从哪算起都行）。
//! 画面里不动的是一张张图，在动的写成动作交给系统自己播；过渡途中整个画面是一张图，每一帧要一次。

pub mod draw;
pub mod format;
pub mod look;
pub mod motion;
pub mod node;
pub mod paint;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use serde::Serialize;

use draw::{Affine, Pen, Piece, Place, Round, split};
use format::{Family, Show, Skin, Tap};
use look::State;
use motion::Flow;
use node::{Cx, Node, Rect};

/// 软件每走一秒、或者有变化时给一份，字段和 `float/reading.rs` 一致
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Reading {
    pub texts: Texts,
    pub studied: f64,
    pub seconds: f64,
    pub dir: i8,
    pub progress: f64,
    pub state: Flags,
    pub colors: Colors,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Texts {
    pub clock: String,
    pub hm: String,
    pub h: String,
    pub mm: String,
    pub ss: String,
    pub sign: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Flags {
    pub running: bool,
    pub over: bool,
    pub drain: bool,
    pub under: bool,
    pub level: u8,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Colors {
    pub plan: String,
    pub accent: String,
    pub under: String,
}

impl Texts {
    fn get(&self, show: Show) -> &str {
        match show {
            Show::Clock => &self.clock,
            Show::Hm => &self.hm,
            Show::H => &self.h,
            Show::Mm => &self.mm,
            Show::Ss => &self.ss,
            Show::Sign => &self.sign,
        }
    }
}

/// `skins/` 里的皮肤，编译时放进来：名字、内容（`build.rs` 生成）
const BUILT_IN: &[(&str, &str)] = include!(concat!(env!("OUT_DIR"), "/skins.rs"));

/// 按名字找皮肤
pub fn named(name: &str) -> Option<Skin> {
    let (_, json) = BUILT_IN.iter().find(|(known, _)| *known == name)?;
    Skin::read(json).ok()
}

/// 哪种字，多大（物理像素），数字是不是一样宽
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Face {
    pub family: Family,
    pub weight: u16,
    pub size: f32,
    pub tabular: bool,
}

/// 一个字的灰度图，没按字色调过浓淡；`x`、`y` 是左上角离原点多远
pub struct Glyph {
    pub x: i32,
    pub y: i32,
    pub w: usize,
    pub h: usize,
    pub a: Vec<u8>,
}

/// 字体由各个平台自己提供
pub trait Fonts {
    /// 一个字多宽，物理像素
    fn advance(&self, face: &Face, ch: char) -> f32;
    /// 基线以上、以下各多高，取整过
    fn rise(&self, face: &Face) -> (f32, f32);
    /// 系统里设的文字对比度
    fn contrast(&self) -> f32;
    /// 把字画在 `(quarter / 4, 0)`
    fn glyph(&self, face: &Face, ch: char, quarter: u8) -> Rc<Glyph>;
}

/// 逻辑像素；`radius` 是圆角的半径
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Size {
    pub width: f32,
    pub height: f32,
    pub radius: f32,
}

impl Size {
    pub fn inset(&self) -> f32 {
        self.radius * (1.0 - std::f32::consts::FRAC_1_SQRT_2)
    }
}

/// 摆在窗口的哪里
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct View {
    /// 一个逻辑像素是几个物理像素：屏幕缩放 × 悬浮窗自己的缩放
    pub k: f32,
    /// 哪个角不动，0 是左 / 上，1 是右 / 下，以及它在窗口里的位置（物理像素）。变宽时往另一边长
    pub dock: [f32; 2],
    pub at: [f32; 2],
    /// 悬停放大时的中心，从左上角算起：横、竖各是占宽高的几成，再加几个逻辑像素。
    /// 贴边时用 `Size::inset` 正好在圆角的弧上，贴边的一侧不会跑出去
    pub pivot: [[f32; 2]; 2],
}

pub struct Frame {
    pub pieces: Vec<Piece>,
    /// 能用到什么时候。过渡途中就是现在：下一帧要重新拿
    pub until: f64,
    /// 最外层的形状现在在哪，放大、变宽都算进去；能点的地方。窗口里的物理像素
    pub body: Round,
    pub taps: Vec<(Tap, Round)>,
}

pub struct Player {
    skin: Skin,
    dark: bool,
    calm: bool,
    fonts: Rc<dyn Fonts>,
    view: View,
    state: State,
    reading: Option<Reading>,
    flow: Flow,
    root: Node,
}

/// 用现在的状态拼一个 `Cx`。写成宏是因为树要同时能改
macro_rules! cx {
    ($me:ident, $now:expr) => {
        Cx {
            skin: &$me.skin,
            reading: $me.reading.as_ref().expect("先 update 再画"),
            flow: &$me.flow,
            fonts: &*$me.fonts,
            dark: $me.dark,
            calm: $me.calm,
            k: $me.view.k,
            now: $now,
        }
    };
}

impl Player {
    /// `calm` 是减弱动画：样子直接换，也不一直转
    pub fn new(skin: Skin, dark: bool, calm: bool, fonts: Rc<dyn Fonts>, view: View) -> Self {
        let text = |value: &serde_json::Value| {
            value
                .as_str()
                .map_or_else(|| value.to_string(), str::to_owned)
        };
        let mut state: State = skin
            .options
            .iter()
            .map(|(name, o)| (name.clone(), text(&o.default)))
            .collect();
        state.extend(["open", "pressed"].map(|name| (name.to_owned(), "false".to_owned())));
        let root = Node::new(skin.expand(&skin.root), None, 0.0, false);
        Self {
            skin,
            dark,
            calm,
            fonts,
            view,
            state,
            reading: None,
            flow: Flow::default(),
            root,
        }
    }

    /// 新的读数：每走一秒、开始、暂停、改了已学时给一次
    pub fn update(&mut self, reading: Reading, now: f64) {
        let running = reading.state.running;
        let was = self.reading.as_ref().map(|reading| reading.state.running);
        // 改了已学、跨天才重新对表；正常走秒、开始、暂停都不打断
        if was.is_none() || (reading.studied - self.flow.seconds(now)).abs() > 2.0 {
            self.flow.jump(reading.studied, running, now);
        } else if was != Some(running) {
            self.flow.run(running, now);
        }
        let Flags {
            over,
            drain,
            under,
            level,
            ..
        } = reading.state;
        for (name, on) in [
            ("running", running),
            ("over", over),
            ("drain", drain),
            ("under", under),
        ] {
            self.state.insert(name.to_owned(), on.to_string());
        }
        self.state.insert("level".to_owned(), level.to_string());
        let texts = &reading.texts;
        for (name, text) in [
            ("clock", &texts.clock),
            ("hm", &texts.hm),
            ("h", &texts.h),
            ("mm", &texts.mm),
            ("ss", &texts.ss),
            ("sign", &texts.sign),
        ] {
            self.state
                .insert(name.to_owned(), (!text.is_empty()).to_string());
        }
        self.reading = Some(reading);
        self.apply(now, was.is_none());
    }

    /// 鼠标停上来（open）、按住（pressed）、皮肤的选项
    pub fn set(&mut self, name: &str, value: &str, now: f64) {
        self.state.insert(name.to_owned(), value.to_owned());
        if self.reading.is_some() {
            self.apply(now, false);
        }
    }

    /// 换了深浅色：颜色照皮肤写的过渡走
    pub fn dark(&mut self, dark: bool, now: f64) {
        if std::mem::replace(&mut self.dark, dark) != dark && self.reading.is_some() {
            self.apply(now, false);
        }
    }

    /// 换了屏幕缩放、换了停靠的边
    pub fn place(&mut self, view: View) {
        self.view = view;
    }

    fn apply(&mut self, now: f64, first: bool) {
        self.root
            .apply(&cx!(self, now), &self.state, "#000000", first);
    }

    /// 排好以后多大。给了 `state` 就是「要是这样」会多大，展开时变宽多少就是各量一次相减
    pub fn size(&self, state: &[(&str, &str)]) -> Size {
        let mut all = self.state.clone();
        all.extend(
            state
                .iter()
                .map(|(name, value)| ((*name).to_owned(), (*value).to_owned())),
        );
        let cx = Cx {
            k: 1.0,
            ..cx!(self, 0.0)
        };
        let mut root = Node::new(self.skin.expand(&self.skin.root), None, 0.0, false);
        root.apply(&cx, &all, "#000000", true);
        let (width, height) = root.natural(&cx);
        let radius = root.get(format::Prop::Radius, 0.0).unwrap_or(vec![0.0; 2]);
        let half = width.min(height) / 2.0;
        Size {
            width,
            height,
            radius: (radius[0] + radius[1] * half * 2.0).min(half),
        }
    }

    /// 这一刻的画面
    pub fn frame(&self, now: f64) -> Frame {
        let cx = cx!(self, now);
        let running = cx.reading.state.running;
        let mut busy = self.flow.ramping(now) || self.root.busy(now);
        let mut frame = self.draw(&cx, running && !busy);
        // 停下以后没走完的换字，也一帧一帧画完
        busy |= !running && frame.until < f64::INFINITY;
        if busy {
            frame.until = now;
        }
        frame
    }

    /// 整个画面合成一张图，弹入动画、截图用
    pub fn still(&self, now: f64) -> Frame {
        self.draw(&cx!(self, now), false)
    }

    fn draw(&self, cx: &Cx, live: bool) -> Frame {
        let (w, h) = self.root.natural(cx);
        let View { k, dock, at, pivot } = self.view;
        let rect = Rect {
            x: at[0] - w * dock[0],
            y: at[1] - h * dock[1],
            w,
            h,
        };
        let pivot = [0, 1].map(|i| [w, h][i] * pivot[i][0] + pivot[i][1] * k);
        let pen = Pen {
            cx,
            until: Cell::new(f64::INFINITY),
            body: Cell::default(),
            taps: RefCell::default(),
        };
        let place = Place {
            m: Affine::SAME,
            ink: [0.0, 0.0, 0.0, 1.0],
            text: None,
            slide: 0.0,
            live,
            canvas: false,
        };
        let mut draws = Vec::new();
        pen.node(&self.root, rect, Some(pivot), &place, &mut draws);
        Frame {
            pieces: split(draws),
            until: pen.until.get(),
            body: pen.body.get(),
            taps: pen.taps.take(),
        }
    }
}

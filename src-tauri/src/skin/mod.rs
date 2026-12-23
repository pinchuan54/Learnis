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
use std::collections::BTreeMap;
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
    /// 表上的秒数，和它接下来变大（1）还是变小（-1），指针、刻度照着走
    pub seconds: f64,
    pub heading: i8,
    /// 换字往哪边滚。只有倒计时减到 0 的那一秒和 `heading` 不同
    pub dir: i8,
    pub progress: f64,
    pub state: Flags,
    pub colors: Colors,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Texts {
    pub clock: String,
    pub hm: String,
    pub hh: String,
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
            Show::Hh => &self.hh,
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

/// 能用在悬浮窗里的皮肤，按该列出来的顺序：名字、内容
pub fn for_float() -> Vec<(&'static str, Skin)> {
    let read = |(name, json): &(&'static str, &str)| Some((*name, Skin::read(json).ok()?));
    let mut all: Vec<_> = BUILT_IN.iter().filter_map(read).collect();
    all.retain(|(_, skin)| skin.float);
    all.sort_by_key(|(_, skin)| skin.order);
    all
}

/// 设置里选的悬浮窗皮肤；没有这个了、或者不能用在悬浮窗里，就用第一个
pub fn chosen(name: &str) -> (&'static str, Skin) {
    let mut all = for_float();
    let at = all.iter().position(|(known, _)| *known == name);
    all.swap_remove(at.unwrap_or(0))
}

/// 选项的值写进条件里是什么字
pub fn text(value: &serde_json::Value) -> String {
    let text = value.as_str().map(str::to_owned);
    text.unwrap_or_else(|| value.to_string())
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
    /// 慢慢起停的钟，和跟数字分秒不差的钟（每秒一下的用它）
    flow: Flow,
    beat: Flow,
    root: Node,
}

/// 用现在的状态拼一个 `Cx`。写成宏是因为树要同时能改
macro_rules! cx {
    ($me:ident, $now:expr) => {
        Cx {
            skin: &$me.skin,
            reading: $me.reading.as_ref().expect("先 update 再画"),
            flow: &$me.flow,
            beat: &$me.beat,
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
        let options = skin.choose(&BTreeMap::new());
        let mut state: State = options
            .iter()
            .map(|(name, value)| (name.clone(), text(value)))
            .collect();
        state.extend(["open", "pressed"].map(|name| (name.to_owned(), "false".to_owned())));
        // 只有主窗口里能拖着调时间
        state.insert("grab".to_owned(), String::new());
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
            beat: Flow::default(),
            root,
        }
    }

    /// 新的读数：每走一秒、开始、暂停、改了已学时给一次
    pub fn update(&mut self, reading: Reading, now: f64) {
        let running = reading.state.running;
        let was = self.reading.as_ref().map(|reading| reading.state.running);
        let off = |clock: &Flow| (reading.studied - clock.seconds(now)).abs();
        if was != Some(running) || off(&self.beat) > 0.05 {
            self.beat.jump(reading.studied, running, now);
        }
        // 改了已学、跨天才重新对表；正常走秒、开始、暂停都不打断
        if was.is_none() || off(&self.flow) > 2.0 {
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
            ("hh", &texts.hh),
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

    /// 整个画面合成一张图
    #[cfg(test)]
    fn still(&self, now: f64) -> Frame {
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
            zoom: 1.0,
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

#[cfg(test)]
mod tests {
    use super::draw::{Draw, Piece};
    use super::motion::{Motion, What};
    use super::paint::Painter;
    use super::*;
    use serde_json::json;

    /// 假字体：每个字宽半个字高，涂满一块
    struct Blocks;
    impl Fonts for Blocks {
        fn advance(&self, face: &Face, _: char) -> f32 {
            face.size * 0.5
        }
        fn rise(&self, face: &Face) -> (f32, f32) {
            (face.size.round(), (face.size * 0.3).round())
        }
        fn contrast(&self) -> f32 {
            1.0
        }
        fn glyph(&self, face: &Face, _: char, _: u8) -> Rc<Glyph> {
            let (w, h) = ((face.size * 0.5) as usize, face.size as usize);
            Rc::new(Glyph {
                x: 0,
                y: -(h as i32),
                w,
                h,
                a: vec![255; w * h],
            })
        }
    }

    fn reading(ss: &str, running: bool) -> Reading {
        let text = str::to_owned;
        Reading {
            texts: Texts {
                clock: format!("1:36:{ss}"),
                hm: text("1:36"),
                hh: text("01"),
                h: text("1"),
                mm: text("36"),
                ss: text(ss),
                sign: String::new(),
            },
            studied: 4986.0,
            seconds: 5814.0,
            heading: -1,
            dir: -1,
            progress: 0.46,
            state: Flags {
                running,
                over: false,
                drain: true,
                under: false,
                level: 0,
            },
            colors: Colors {
                plan: text("#0a84ff"),
                accent: text("#0a84ff"),
                under: text("#0a84ff"),
            },
        }
    }

    fn player(skin: Skin) -> Player {
        let view = View {
            k: 1.0,
            dock: [1.0, 0.0],
            at: [220.0, 20.0],
            pivot: [[1.0, -4.4], [0.0, 4.4]],
        };
        Player::new(skin, true, false, Rc::new(Blocks), view)
    }

    fn picture(pieces: &[Piece]) -> &[Draw] {
        match pieces {
            [Piece::Picture(draws)] => draws,
            _ => panic!("应该只有一张图，现在有 {} 块", pieces.len()),
        }
    }

    /// 每份皮肤在每种状态下都能画：名字、颜色、快慢没写错
    #[test]
    fn every_skin_draws_in_every_state() {
        for (name, _) in BUILT_IN {
            let mut player = player(named(name).unwrap());
            let mut options = Vec::new();
            for (key, option) in &player.skin.options {
                let values = match &option.choices[..] {
                    [] => vec!["true".to_owned(), "false".to_owned()],
                    choices => choices.iter().map(|(value, _)| value.clone()).collect(),
                };
                options.push((key.clone(), values));
            }
            let mut now = 0.0;
            for i in 0..64 {
                let on = |bit: i32| i >> bit & 1 == 1;
                let mut next = reading(if on(0) { "54" } else { "53" }, on(1));
                next.state = Flags {
                    running: on(1),
                    over: on(2),
                    drain: !on(2),
                    under: on(3),
                    level: (i % 4) as u8,
                };
                next.texts.sign = if on(2) { "+".into() } else { String::new() };
                next.texts.h = if on(3) { String::new() } else { "1".into() };
                player.update(next, now);
                for (key, value) in [("open", on(4)), ("pressed", on(5))] {
                    player.set(key, &value.to_string(), now);
                }
                for (key, values) in &options {
                    player.set(key, &values[i as usize % values.len()], now);
                }
                for at in [now, now + 0.1, now + 2.0] {
                    assert!(!player.frame(at).pieces.is_empty(), "{name}");
                }
                now += 2.0;
            }
            let window = Rect {
                x: 0.0,
                y: 0.0,
                w: 400.0,
                h: 400.0,
            };
            let still = player.still(now);
            let canvas = Painter::new(Rc::new(Blocks)).picture(picture(&still.pieces), window);
            assert!(canvas.px.iter().any(|px| px[3] > 0.5), "{name}");
        }
    }

    /// 三种形态收起、展开时多大。每一格数字的宽往上取整到 1/64
    #[test]
    fn every_form_knows_its_size() {
        // 两头 11 + 12，圆点 8，隔 7，七格数字；展开时圆点变成 22 的按钮，左边少留 7
        let minimal = 11.0 + 8.0 + 7.0 + 7.0 * 6.875 + 12.0;
        // 两头各 5，三张牌两边各留 4，隔 3；展开时多一个 22 的按钮，隔 5
        let flip = 10.0 + (8.0 + 7.359_375) + 2.0 * (3.0 + 8.0 + 14.703_125);
        for (name, closed, opened, height, radius) in [
            ("minimal", minimal, minimal + 7.0, 32.0, 16.0),
            ("flip", flip, flip + 27.0, 34.0, 10.0),
            ("dial", 56.0, 56.0, 56.0, 28.0),
        ] {
            let mut player = player(named(name).unwrap());
            player.update(reading("54", true), 0.0);
            for (open, width) in [("false", closed), ("true", opened)] {
                let size = player.size(&[("open", open)]);
                assert!((size.width - width).abs() < 0.01, "{name}：{size:?}");
                assert_eq!((size.height, size.radius), (height, radius), "{name}");
            }
        }
    }

    /// 文字自己的留白算进宽里，字从留白后面排起
    #[test]
    fn text_starts_after_its_padding() {
        let skin = json!({
            "format": 1, "name": "留白", "font": { "family": "display", "weight": 600 }, "colors": {},
            "timings": { "look": [0.3, "ease"], "move": [0.3, "ease"] },
            "root": { "text": { "size": 20, "words": ":" }, "pad": [6, 3] }
        });
        let mut player = player(Skin::read(&skin.to_string()).unwrap());
        player.update(reading("54", true), 0.0);
        let frame = player.still(0.0);
        assert_eq!(frame.body.rect.w, 6.0 + 10.0 + 3.0);
        let [Draw::Glyph { at, .. }] = picture(&frame.pieces) else {
            panic!("只有一个字：{:?}", frame.pieces);
        };
        assert_eq!(at[0], frame.body.rect.x + 6.0);
    }

    /// 窗口只露出一角时，和整张画好再裁下来一样：图形、描边、投影都只算露出来的那部分
    #[test]
    fn a_corner_looks_like_the_whole() {
        let skin = json!({
            "format": 1, "name": "角", "font": { "family": "display", "weight": 600 }, "colors": {},
            "shadows": { "soft": [[3, 5, 12, 0, "#000000 50%"], [0, 1, 3, 0, "#000000 35%"]] },
            "timings": { "look": [0.3, "ease"], "move": [0.3, "ease"] },
            "root": {
                "width": 80, "height": 80, "box": 80, "path": "M10 8L70 20L30 70Z",
                "fill": "#ff9f0a", "stroke": "#0a84ff", "thick": 5, "shadow": "soft"
            }
        });
        let mut player = player(Skin::read(&skin.to_string()).unwrap());
        player.update(reading("54", true), 0.0);
        let frame = player.still(0.0);
        let painter = Painter::new(Rc::new(Blocks));
        // 右上角在 (220, 20)
        let area = |x, y, w, h| Rect { x, y, w, h };
        let whole = painter.picture(picture(&frame.pieces), area(100.0, 0.0, 160.0, 140.0));
        let corner = painter.picture(picture(&frame.pieces), area(150.0, 40.0, 30.0, 25.0));
        assert_eq!((corner.w, corner.h), (30, 25));
        let [right, down] = [corner.x - whole.x, corner.y - whole.y].map(|v| v as usize);
        for (i, px) in corner.px.iter().enumerate() {
            let (x, y) = (right + i % corner.w, down + i / corner.w);
            for (a, b) in px.iter().zip(whole.px[y * whole.w + x]) {
                assert!((a - b).abs() < 1e-4, "({x}, {y})：{a} {b}");
            }
        }
    }

    #[test]
    fn idle_seconds_only_redraw_the_digit() {
        let mut player = player(named("minimal").unwrap());
        player.update(reading("54", true), 0.0);
        let before = player.frame(0.5);
        assert_eq!(before.until, f64::INFINITY);
        player.update(reading("53", true), 1.0);
        let rolling = player.frame(1.0);
        assert!((rolling.until - 1.56).abs() < 1e-6, "滚完要再醒一次");
        let after = player.frame(1.6);
        assert_eq!(after.until, f64::INFINITY);
        let changed = |a: &Frame, b: &Frame| {
            let fresh = a.pieces.iter().filter(|piece| !b.pieces.contains(piece));
            fresh.count()
        };
        assert_eq!(changed(&after, &before), 1, "只有最后一位重画");
        assert_eq!(changed(&rolling, &before), 2, "滚动时是旧字和新字两块");
    }

    #[test]
    fn transitions_are_one_picture_per_frame() {
        let mut player = player(named("minimal").unwrap());
        player.update(reading("54", true), 0.0);
        player.set("open", "true", 1.0);
        let during = player.frame(1.1);
        assert_eq!(during.until, 1.1);
        picture(&during.pieces);
        assert!(player.frame(2.0).pieces.len() > 1, "过渡完交还给系统播");
        // 暂停以后什么都不动，也不用再醒
        player.update(reading("54", false), 3.0);
        let paused = player.frame(4.0);
        assert_eq!(paused.until, f64::INFINITY);
        picture(&paused.pieces);
    }

    /// 画面里交给系统播的动作
    fn motions(pieces: &[Piece]) -> Vec<Motion> {
        let inside = |piece: &Piece| match piece {
            Piece::Picture(_) => Vec::new(),
            Piece::Moving { group, kids } => [group.motions.clone(), motions(kids)].concat(),
        };
        pieces.iter().flat_map(inside).collect()
    }

    /// 读数停在这一秒或者正在走，已学是 `studied`
    fn studied(studied: f64, running: bool) -> Reading {
        Reading {
            studied,
            ..reading("54", running)
        }
    }

    /// 脉搏和数字同时换秒，不管是暂停着打开的，还是途中换了别处的钟
    #[test]
    fn pulse_beats_with_the_digits() {
        let mut player = player(named("minimal").unwrap());
        player.set("flow", "pulse", 0.0);
        player.update(studied(100.25, false), 0.0);
        player.update(studied(100.25, true), 5.0);
        let beat = |player: &Player, now| {
            let found = motions(&player.frame(now).pieces);
            let pulse = found.iter().find(|motion| motion.what == What::Scale);
            pulse.expect("圆点在跳").phase(now)
        };
        // 开始后 0.75 秒是 101 秒，每到整秒从头跳
        for (now, phase) in [(6.0, 0.25), (6.75, 0.0), (9.0, 0.25)] {
            let off = beat(&player, now) - phase;
            assert!((off - off.round()).abs() < 1e-4, "{now} 秒");
        }
        // 主窗口的表比这边慢 0.6 秒
        player.update(studied(104.0, true), 9.35);
        assert!(beat(&player, 9.35) < 1e-4);
    }

    /// 倒计时减到 0 的那一刻，刻度带从停的地方掉头往前走
    #[test]
    fn ruler_turns_around_at_the_target() {
        let mut player = player(named("minimal").unwrap());
        player.set("flow", "ruler", 0.0);
        let mut place = |seconds, heading, now| {
            let reading = Reading {
                seconds,
                heading,
                ..studied(100.0 + now, true)
            };
            player.update(reading, now);
            let found = motions(&player.frame(now).pieces);
            let ruler = found.iter().find(|motion| motion.what == What::X);
            let ruler = ruler.expect("刻度带在走");
            let lap = (ruler.keys[0].1 - ruler.keys[1].1).abs();
            [0.0, 0.25].map(|later| (ruler.at(now + later) / lap).rem_euclid(1.0))
        };
        let [before, turn] = place(0.25, -1, 0.75);
        let [same, after] = place(0.0, 1, 1.0);
        let apart = |a: f32, b: f32| ((a - b) - (a - b).round()).abs();
        assert!(apart(turn, same) < 1e-4, "{turn} {same}");
        assert!(apart(after, before) < 1e-4, "{after} {before}");
        assert!(apart(after, same) > 1e-3);
    }

    /// 呼吸对不上整秒，每次都从最亮开始，不会忽然暗一下
    #[test]
    fn breathing_starts_from_the_top() {
        let mut player = player(named("minimal").unwrap());
        player.set("flow", "none", 0.0);
        player.update(studied(100.0, true), 0.0);
        for (away, back) in [(3.3, 4.1), (7.7, 9.2)] {
            player.set("open", "true", away);
            player.set("open", "false", back);
            let since = motions(&player.frame(back + 0.6).pieces);
            let breath = since.iter().find(|motion| motion.what == What::Opacity);
            let start = breath.expect("圆点在呼吸").start;
            assert!((start - back).abs() < 1e-6, "{start} {back}");
        }
    }

    /// 减弱动画时不跳，圆点就是平时那么大
    #[test]
    fn calm_pulse_rests_at_its_own_size() {
        let mut player = Player {
            calm: true,
            ..player(named("minimal").unwrap())
        };
        player.set("flow", "pulse", 0.0);
        player.update(studied(100.0, true), 0.0);
        let frame = player.frame(0.5);
        assert!(motions(&frame.pieces).is_empty());
        assert_eq!(frame.taps[0].1.rect.w, 8.0);
    }

    /// 小圆表的按钮要鼠标停上来才显出来，看不见的时候也能点
    #[test]
    fn a_clear_button_still_takes_taps() {
        let mut player = player(named("dial").unwrap());
        player.update(reading("54", true), 0.0);
        let taps = player.frame(0.0).taps;
        let [(Tap::Toggle, area)] = taps[..] else {
            panic!("只有一个按钮");
        };
        assert!((area.rect.w - 28.0 * 0.8).abs() < 1e-3, "{area:?}");
    }

    /// 一直在转的层，里面按两倍大画，能点的地方还是原来那么大
    #[test]
    fn tap_area_ignores_how_big_it_is_drawn() {
        let button = json!({ "width": 20, "height": 20, "fill": "#ffffff", "tap": "toggle" });
        let skin = json!({
            "format": 1, "name": "转", "font": { "family": "display", "weight": 600 }, "colors": {},
            "timings": { "look": [0.3, "ease"], "move": [0.3, "ease"] },
            "root": {
                "width": 80, "height": 80, "fill": "#000000",
                "children": [{
                    "width": 60, "height": 60,
                    "rotate": { "every": 60, "keys": [0, 360] },
                    "children": [button]
                }]
            }
        });
        let mut player = player(Skin::read(&skin.to_string()).unwrap());
        let mut next = reading("00", true);
        next.studied = 3600.0;
        player.update(next, 0.0);
        let frame = player.frame(0.0);
        assert!(frame.pieces.len() > 1, "转动交给系统播");
        // 右上角在 (220, 20)，按钮在正中
        let want = Rect {
            x: 170.0,
            y: 50.0,
            w: 20.0,
            h: 20.0,
        };
        let [(Tap::Toggle, area)] = frame.taps[..] else {
            panic!("只有一个按钮");
        };
        assert_eq!(area.rect, want);
        assert_eq!(player.still(0.0).taps, frame.taps);
    }

    /// 重复的刻度画几格宽、几行高，和 Edge 一样（各种缩放下量出来的）
    #[test]
    fn ticks_are_as_big_as_in_the_browser() {
        let skin = json!({
            "format": 1, "name": "刻度", "font": { "family": "display", "weight": 600 }, "colors": {},
            "timings": { "look": [0.3, "ease"], "move": [0.3, "ease"] },
            "root": {
                "width": 80, "height": 80,
                "children": [
                    { "width": 1, "height": 3, "bottom": 0, "fill": "#ffffff", "repeat": { "x": -4 } }
                ]
            }
        });
        // 正好是一半的，宽舍去；高看底边落在哪
        for (k, top, size) in [
            (1.0, 20.0, (1.0, 3.0)),
            (1.25, 20.0, (1.0, 4.0)),
            (1.5, 20.0, (1.0, 4.0)),
            (1.5, 20.6, (1.0, 5.0)),
            (1.75, 20.0, (2.0, 5.0)),
            (2.0, 20.0, (2.0, 6.0)),
            (2.25, 20.0, (2.0, 7.0)),
        ] {
            let mut player = player(Skin::read(&skin.to_string()).unwrap());
            player.place(View {
                k,
                at: [320.4, top],
                ..player.view
            });
            player.update(reading("54", true), 0.0);
            let frame = player.still(0.0);
            let [_, Draw::Box(tick, _), ..] = picture(&frame.pieces) else {
                panic!("第一个是最右边那根，可能被切掉一截，看第二个");
            };
            assert_eq!((tick.rect.w, tick.rect.h), size, "{k} 倍");
            // 从取整后的左边算起
            let left = (320.4 - 80.0 * k).round();
            assert!(
                (tick.rect.x - left - 75.0 * k).abs() < 1e-3,
                "{k} 倍：{tick:?}"
            );
        }
    }

    #[test]
    fn docked_corner_stays_put() {
        let mut player = player(named("flip").unwrap());
        player.update(reading("54", true), 0.0);
        let wide = player.still(0.0).body.rect;
        let mut next = reading("54", true);
        next.texts.h = String::new();
        player.update(next, 1.0);
        let narrow = player.still(3.0).body.rect;
        assert!(narrow.w < wide.w);
        assert_eq!((narrow.right(), narrow.y), (wide.right(), wide.y));
    }
}

//! 图层树：记住每一层要变成什么样、正在走的过渡，算出它的位置和大小。

use std::collections::HashMap;

use super::format::{By, Family, Layer, Look, Num, Paint, Prop, Repeat, Show, Skin, Stop, Value};
use super::look::{Aim, Rgba, State, color, holds};
use super::motion::{Curve, Flow, Motion, Track, What};
use super::{Face, Fonts, Reading};

/// 算一遍画面要用到的东西
pub struct Cx<'a> {
    pub skin: &'a Skin,
    pub reading: &'a Reading,
    pub flow: &'a Flow,
    pub beat: &'a Flow,
    pub fonts: &'a dyn Fonts,
    pub dark: bool,
    /// 减弱动画：样子直接换，也不一直转
    pub calm: bool,
    /// 一个逻辑像素是几个物理像素
    pub k: f32,
    pub now: f64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn right(&self) -> f32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }
    /// 四条边各自取整，浏览器画方框前都这么做
    pub fn snap(&self) -> Self {
        let (x, y) = (self.x.round(), self.y.round());
        Self {
            x,
            y,
            w: self.right().round() - x,
            h: self.bottom().round() - y,
        }
    }
    pub fn grow(&self, by: f32) -> Self {
        Self {
            x: self.x - by,
            y: self.y - by,
            w: self.w + by * 2.0,
            h: self.h + by * 2.0,
        }
    }
    /// 装得下两个的
    pub fn union(self, other: Self) -> Self {
        let (x, y) = (self.x.min(other.x), self.y.min(other.y));
        Self {
            x,
            y,
            w: self.right().max(other.right()) - x,
            h: self.bottom().max(other.bottom()) - y,
        }
    }
    /// 重叠的部分
    pub fn intersect(self, other: Self) -> Self {
        let (x, y) = (self.x.max(other.x), self.y.max(other.y));
        Self {
            x,
            y,
            w: (self.right().min(other.right()) - x).max(0.0),
            h: (self.bottom().min(other.bottom()) - y).max(0.0),
        }
    }
}

/// 位数变了，格子的宽度这样伸缩
const GROW: (f64, Curve) = (0.42, Curve([0.22, 1.0, 0.36, 1.0]));

/// 每一位单独换字时的一格
#[derive(Debug, Clone, PartialEq)]
pub struct Slot {
    pub ch: char,
    /// 从哪个字换过来，什么时候开始换
    pub was: Option<char>,
    pub since: f64,
    /// 新多出来的在变宽（1），多余的在变窄（-1）
    grow: i8,
}

/// 整层一起换字：原来显示什么，什么时候开始换
#[derive(Debug, Clone, PartialEq)]
pub struct Turn {
    pub was: String,
    pub since: f64,
}

pub struct Node {
    pub layer: Layer,
    pub kids: Vec<Node>,
    show: Option<Show>,
    /// 照样画很多份时，这一份转了多少度
    pub turned: f32,
    /// 从它开始是一张画布：它是图形，或者里面全是图形，外面不是
    pub canvas: bool,
    /// 写过的项。别的都是默认值，不用管
    props: Vec<Prop>,
    pub on: bool,
    pub look: Look,
    tracks: HashMap<Prop, Track>,
    /// 一直在动的，出现时钟走到几
    since: HashMap<Prop, f64>,
    pub text: String,
    pub slots: Vec<Slot>,
    pub turn: Option<Turn>,
}

/// 排版的最小单位是 1/64 像素，和浏览器一样
fn unit(v: f32) -> f32 {
    (v * 64.0).trunc() / 64.0
}

pub fn path_numbers(path: &str) -> Vec<f32> {
    let numbers = path.split(|c: char| c.is_ascii_uppercase() || c == ' ');
    numbers
        .filter(|s| !s.is_empty())
        .map(|s| s.parse().expect("路径里的数"))
        .collect()
}

/// 一直在动的：每隔几秒一遍的，和跟着秒走的
fn loops(value: &Value) -> bool {
    matches!(
        value,
        Value::Every { .. } | Value::By { by: By::Minute, .. }
    )
}

fn mix(keys: &[(f32, Num)], phase: f32) -> Num {
    let next = keys
        .iter()
        .position(|key| key.0 >= phase)
        .unwrap_or(keys.len() - 1)
        .max(1);
    let ((from, a), (to, b)) = (keys[next - 1], keys[next]);
    let k = if to > from {
        (phase - from) / (to - from)
    } else {
        1.0
    };
    Num {
        px: a.px + (b.px - a.px) * k,
        part: a.part + (b.part - a.part) * k,
    }
}

/// 不自己动的值现在是多少；隔几秒来一遍的取它收住时的样子
fn still(value: &Value, reading: &Reading) -> Num {
    let part = |period: f64| (reading.seconds / period).rem_euclid(1.0) as f32;
    match value {
        Value::Still(num) => *num,
        Value::Every { keys, .. } => keys.0[keys.0.len() - 1].1,
        Value::By { by, keys } => {
            let phase = match by {
                By::Minute => part(60.0),
                By::Hour => part(3600.0),
                By::Halfday => part(43200.0),
                By::Progress => reading.progress as f32,
            };
            mix(&keys.0, phase)
        }
    }
}

/// 一直在动的值写成一个动作；`since` 是它出现时钟走到几，`px` 把值换算成动作用的单位
fn motion(value: &Value, what: What, cx: &Cx, since: f64, px: &dyn Fn(Num) -> f32) -> Motion {
    let ahead = cx.flow.seconds(cx.now);
    let (seconds, at, keys, ease, back) = match value {
        Value::Every { every, keys, ease } => {
            // 每秒一下的和数字同时换秒；周期带小数的对不上整秒，从出现那一刻算起
            let at = if *every == 1.0 {
                cx.beat.seconds(cx.now)
            } else if every.fract() == 0.0 {
                ahead
            } else {
                ahead - since
            };
            (f64::from(*every), at, keys, *ease, false)
        }
        Value::By { keys, .. } => {
            let Reading {
                seconds,
                heading,
                studied,
                ..
            } = cx.reading;
            let at = seconds + f64::from(*heading) * (ahead - studied);
            (60.0, at, keys, Curve::LINEAR, *heading < 0)
        }
        Value::Still(_) => unreachable!("不动的值没有动作"),
    };
    let mut keys: Vec<_> = keys.0.iter().map(|&(at, v)| (at, px(v), ease)).collect();
    if keys[keys.len() - 1].0 < 1.0 {
        keys.push((1.0, keys[keys.len() - 1].1, Curve::LINEAR));
    }
    let mut phase = (at / seconds).rem_euclid(1.0);
    if back {
        // 倒着走一遍，等于把路上的值反过来排
        keys = keys
            .into_iter()
            .rev()
            .map(|(at, v, ease)| (1.0 - at, v, ease))
            .collect();
        phase = 1.0 - phase;
    }
    Motion {
        what,
        keys,
        seconds,
        start: cx.now - phase * seconds,
        forever: true,
    }
}

/// 只有图形
fn drawn(layer: &Layer) -> bool {
    let shape = layer.look.has(Prop::Path) || layer.look.has(Prop::Circle);
    let plain =
        layer.own.text.is_none() && !layer.look.has(Prop::Fill) && !layer.own.children.is_empty();
    (shape || plain) && layer.own.children.iter().all(drawn)
}

impl Node {
    /// `layer` 要先展开过 `use`；`inside` 是已经在一张画布里
    pub fn new(mut layer: Layer, show: Option<Show>, turned: f32, inside: bool) -> Self {
        let show = layer.own.show.or(show);
        let canvas = !inside && drawn(&layer);
        let mut kids = Vec::new();
        for kid in std::mem::take(&mut layer.own.children) {
            let (step, count) = match kid.own.repeat {
                Some(Repeat::Turn { rotate, count }) => (rotate, count),
                _ => (0.0, 1),
            };
            kids.extend(
                (0..count).map(|i| Self::new(kid.clone(), show, step * i as f32, inside || canvas)),
            );
        }
        let written = |&&prop: &&Prop| {
            layer.look.has(prop) || layer.own.when.iter().any(|rule| rule.set.has(prop))
        };
        let props = Prop::ALL.iter().filter(written).copied().collect();
        Self {
            props,
            layer,
            kids,
            show,
            turned,
            canvas,
            on: false,
            look: Look::default(),
            tracks: HashMap::new(),
            since: HashMap::new(),
            text: String::new(),
            slots: Vec::new(),
            turn: None,
        }
    }

    /// 按新的状态定下要变成什么样；`first` 时直接到位
    pub fn apply(&mut self, cx: &Cx, state: &State, ink: &str, first: bool) {
        let own = &self.layer.own;
        let shown = |show: Option<Show>| show.map_or("", |show| cx.reading.texts.get(show));
        let first = first || !self.on;
        self.on = own
            .r#if
            .as_ref()
            .is_none_or(|condition| holds(condition, state))
            && (own.show.is_none() || !shown(own.show).is_empty());
        if !self.on {
            self.since.clear();
            return;
        }
        let mut aim = Aim::new(&self.layer, state);
        self.look = std::mem::take(&mut aim.look);
        let ink = self.look.ink.clone().unwrap_or_else(|| ink.to_owned());
        for &prop in &self.props {
            // 一直在动的不算过渡：开始、停下时都直接换
            if !cx.calm && prop != Prop::Trim && self.looping(prop).is_some() {
                let since = self.since.entry(prop);
                since.or_insert_with(|| cx.flow.seconds(cx.now));
                continue;
            }
            self.since.remove(&prop);
            let (to, driven) = target(&self.look, prop, cx, &ink);
            let track = self
                .tracks
                .entry(prop)
                .or_insert_with(|| Track::still(Vec::new()));
            // 跟着读数一格一格走的，没写明过渡、或者只走了不到一个像素，就直接到位；铺满的小方块换颜色也是
            let here = track.at(cx.now);
            let step = here
                .iter()
                .zip(&to)
                .map(|(a, b)| (a - b).abs())
                .fold(0.0, f32::max);
            let tiled = matches!(self.layer.own.repeat, Some(Repeat::Row { .. }));
            if first || cx.calm || tiled || driven && (!aim.eased(prop) || step < 0.004) {
                *track = Track::still(to);
            } else {
                track.go(to, aim.timing(cx.skin, prop), cx.now);
            }
        }

        let words = own.text.as_ref().and_then(|text| text.words.as_deref());
        let text = words.unwrap_or_else(|| shown(self.show)).to_owned();
        if text != self.text {
            let moves = !first && !cx.calm;
            match own.change.as_ref().map(|change| change.each) {
                Some(Some(_)) => self.spell(&text, moves, cx.now),
                Some(None) if moves => {
                    self.turn = Some(Turn {
                        was: std::mem::take(&mut self.text),
                        since: cx.now,
                    });
                }
                _ => {}
            }
            self.text = text;
        }
        for kid in &mut self.kids {
            kid.apply(cx, state, &ink, first);
        }
    }

    /// 每一位单独换：从右边对齐，个数变了就在最左边添几格、收几格
    fn spell(&mut self, text: &str, moves: bool, now: f64) {
        let slots = &mut self.slots;
        slots.retain(|slot| slot.grow >= 0);
        let count = text.chars().count();
        let mut extra = slots.len().saturating_sub(count);
        if moves {
            for slot in &mut slots[..extra] {
                *slot = Slot {
                    ch: slot.ch,
                    was: None,
                    since: now,
                    grow: -1,
                };
            }
        } else {
            slots.drain(..extra);
            extra = 0;
        }
        let fresh = count - (slots.len() - extra);
        let empty = Slot {
            ch: ' ',
            was: None,
            since: now,
            grow: i8::from(moves),
        };
        slots.splice(extra..extra, std::iter::repeat_n(empty, fresh));
        for (i, (slot, ch)) in slots[extra..].iter_mut().zip(text.chars()).enumerate() {
            if i < fresh {
                slot.ch = ch;
            } else if slot.ch != ch {
                *slot = Slot {
                    ch,
                    was: moves.then_some(slot.ch),
                    since: now,
                    grow: 0,
                };
            }
        }
    }

    /// 有过渡正在走，要一帧一帧画
    pub fn busy(&self, now: f64) -> bool {
        self.on
            && (self.tracks.values().any(|track| track.live(now))
                || self
                    .slots
                    .iter()
                    .any(|slot| slot.grow != 0 && now < slot.since + GROW.0)
                || self.kids.iter().any(|kid| kid.busy(now)))
    }

    /// 一项现在的值，没写是 None
    pub fn get(&self, prop: Prop, now: f64) -> Option<Vec<f32>> {
        self.tracks
            .get(&prop)
            .map(|track| track.at(now))
            .filter(|value| !value.is_empty())
    }

    pub fn one(&self, prop: Prop, now: f64) -> Option<f32> {
        self.get(prop, now).map(|value| value[0])
    }

    pub fn rgba(&self, prop: Prop, now: f64) -> Option<Rgba> {
        self.get(prop, now)
            .map(|value| value.try_into().expect("颜色有四个分量"))
    }

    /// 这一项正一直在动
    pub fn looping(&self, prop: Prop) -> Option<&Value> {
        let look = &self.look;
        let value = match prop {
            Prop::X => &look.x,
            Prop::Y => &look.y,
            Prop::Scale => &look.scale,
            Prop::ScaleX => &look.scale_x,
            Prop::Rotate => &look.rotate,
            Prop::Opacity => &look.opacity,
            Prop::Trim => return look.trim.as_ref()?.iter().find(|value| loops(value)),
            _ => &None,
        };
        value.as_ref().filter(|value| loops(value))
    }

    /// 这一项一直在动的话，是什么动作
    pub fn motion(
        &self,
        prop: Prop,
        what: What,
        cx: &Cx,
        px: &dyn Fn(Num) -> f32,
    ) -> Option<Motion> {
        let value = self.looping(prop).filter(|_| !cx.calm)?;
        let since = self.since.get(&prop).copied().unwrap_or_default();
        Some(motion(value, what, cx, since, px))
    }

    /// 只画线的哪一段
    pub fn trim(&self, cx: &Cx) -> Option<[f32; 2]> {
        let ends = self.get(Prop::Trim, cx.now)?;
        let values = self.look.trim.as_ref()?;
        let end = |i: usize| match &values[i] {
            value if loops(value) && !cx.calm => {
                motion(value, What::X, cx, 0.0, &|v| v.px).at(cx.now)
            }
            _ => ends[i].clamp(0.0, 1.0),
        };
        Some([end(0), end(1)])
    }

    pub fn face(&self, cx: &Cx) -> Option<Face> {
        let text = self.layer.own.text.as_ref()?;
        let font = &cx.skin.font;
        Some(Face {
            family: text.family.unwrap_or(font.family),
            weight: text.weight.unwrap_or(font.weight),
            size: text.size * cx.k,
            // 会变的数字一样宽，换字时旁边的才不会跳
            tabular: text.words.is_none(),
        })
    }

    /// 一个字占多宽，带字距
    pub fn advance(&self, face: &Face, ch: char, cx: &Cx) -> f32 {
        let own = self.layer.own.text.as_ref().and_then(|text| text.spacing);
        cx.fonts.advance(face, ch) + own.unwrap_or(cx.skin.font.spacing) * face.size
    }

    /// 每一格现在多宽、多清楚
    pub fn cell(&self, slot: &Slot, face: &Face, cx: &Cx) -> (f32, f32) {
        let k = GROW.1.at(((cx.now - slot.since) / GROW.0) as f32);
        let k = match slot.grow {
            0 => 1.0,
            1 => k,
            _ => 1.0 - k,
        };
        (
            (self.advance(face, slot.ch, cx) * 64.0).ceil() / 64.0 * k,
            k,
        )
    }

    fn length(&self, prop: Prop, cx: &Cx) -> Option<f32> {
        self.one(prop, cx.now).map(|v| unit(v * cx.k))
    }

    pub fn pads(&self, cx: &Cx) -> [f32; 2] {
        self.get(Prop::Pad, cx.now)
            .map_or([0.0; 2], |pad| [unit(pad[0] * cx.k), unit(pad[1] * cx.k)])
    }

    /// 自己摆位置的，不和别的排队
    fn free(&self) -> bool {
        [Prop::Left, Prop::Right, Prop::Top, Prop::Bottom]
            .iter()
            .any(|&side| self.look.has(side))
    }

    fn row(&self) -> bool {
        self.layer.look.has(Prop::Gap)
    }

    /// 不看父层，自己有多大
    pub fn natural(&self, cx: &Cx) -> (f32, f32) {
        let (width, height) = (self.length(Prop::Width, cx), self.length(Prop::Height, cx));
        if let (Some(w), Some(h)) = (width, height) {
            return (w, h);
        }
        let (mut w, mut h) = (0.0f32, 0.0f32);
        if let (Some(text), Some(face)) = (&self.layer.own.text, self.face(cx)) {
            h = unit(text.size * text.line * cx.k);
            w = if self.slots.is_empty() {
                let run: f32 = self
                    .text
                    .chars()
                    .map(|ch| self.advance(&face, ch, cx))
                    .sum();
                (run * 64.0).ceil() / 64.0
            } else {
                self.slots
                    .iter()
                    .map(|slot| self.cell(slot, &face, cx).0)
                    .sum()
            };
        }
        let gap = self.length(Prop::Gap, cx).unwrap_or(0.0);
        for (i, kid) in self
            .kids
            .iter()
            .filter(|kid| kid.on && !kid.free())
            .enumerate()
        {
            let (kw, kh) = kid.natural(cx);
            h = h.max(kh);
            if self.row() {
                w += kw + kid.length(Prop::After, cx).map_or(0.0, |after| after - gap);
                w += if i > 0 { gap } else { 0.0 };
            } else {
                w = w.max(kw);
            }
        }
        let [left, right] = self.pads(cx);
        (width.unwrap_or(w + left + right), height.unwrap_or(h))
    }

    /// 里面的每一层摆在哪，和 `kids` 一一对应
    pub fn arrange(&self, me: Rect, cx: &Cx) -> Vec<Rect> {
        let [left, right] = self.pads(cx);
        let room = me.w - left - right;
        let gap = self.length(Prop::Gap, cx).unwrap_or(0.0);
        let sizes: Vec<_> = self
            .kids
            .iter()
            .map(|kid| if kid.on { kid.natural(cx) } else { (0.0, 0.0) })
            .collect();
        // 里面的比自己大时，从左上角开始往外露
        let lined = self
            .kids
            .iter()
            .zip(&sizes)
            .filter(|(kid, _)| kid.on && !kid.free());
        let (tw, th) = lined.fold((room, me.h), |(w, h), (_, size)| {
            (w.max(size.0), h.max(size.1))
        });
        let mut pen = left;
        let place = |(kid, &(w, h)): (&Self, &(f32, f32))| {
            if !kid.on {
                return Rect::default();
            }
            if kid.free() {
                let side =
                    |from, to, size: Option<f32>, own: f32, all: f32, start: f32, room: f32| {
                        let (from, to) = (kid.length(from, cx), kid.length(to, cx));
                        match (from, to) {
                            (Some(a), Some(b)) => (a, size.unwrap_or(all - a - b)),
                            (Some(a), None) => (a, own),
                            (None, Some(b)) => (all - b - own, own),
                            (None, None) => (start + unit((room - own) / 2.0), own),
                        }
                    };
                let (x, w) = side(
                    Prop::Left,
                    Prop::Right,
                    kid.length(Prop::Width, cx),
                    w,
                    me.w,
                    left,
                    room,
                );
                let (y, h) = side(
                    Prop::Top,
                    Prop::Bottom,
                    kid.length(Prop::Height, cx),
                    h,
                    me.h,
                    0.0,
                    me.h,
                );
                return Rect {
                    x: me.x + x,
                    y: me.y + y,
                    w,
                    h,
                };
            }
            let y = me.y + unit((th - h) / 2.0);
            if self.row() {
                let x = me.x + pen;
                pen += w + kid.length(Prop::After, cx).unwrap_or(gap);
                Rect { x, y, w, h }
            } else {
                Rect {
                    x: me.x + left + unit((tw - w) / 2.0),
                    y,
                    w,
                    h,
                }
            }
        };
        self.kids.iter().zip(&sizes).map(place).collect()
    }
}

/// 线画哪一段
fn ends(look: &Look, cx: &Cx) -> [f32; 2] {
    look.trim.as_ref().map_or([0.0, 1.0], |ends| {
        ends.each_ref().map(|v| still(v, cx.reading).px)
    })
}

/// 一项要变成的值，写成一串数；第二个是它在跟着读数走
fn target(look: &Look, prop: Prop, cx: &Cx, ink: &str) -> (Vec<f32>, bool) {
    let paint = |expr: &str| color(expr, &|name| cx.color(name, ink)).to_vec();
    let one = |v: Option<f32>| v.map_or(Vec::new(), |v| vec![v]);
    let num = |v: Num| vec![v.px, v.part];
    let value = |v: &Option<Value>, rest: f32| match v {
        Some(v) => (num(still(v, cx.reading)), matches!(v, Value::By { .. })),
        None => (vec![rest, 0.0], false),
    };
    let fixed = match prop {
        Prop::Left => one(look.left),
        Prop::Right => one(look.right),
        Prop::Top => one(look.top),
        Prop::Bottom => one(look.bottom),
        Prop::Width => one(look.width),
        Prop::Height => one(look.height),
        Prop::Gap => one(look.gap),
        Prop::After => one(look.after),
        Prop::Pad => look.pad.map_or(vec![0.0; 2], |pad| pad.to_vec()),
        Prop::Circle => one(look.circle),
        Prop::Thick => vec![look.thick.unwrap_or(1.0)],
        Prop::Box => one(look.r#box),
        Prop::Path => look.path.as_deref().map_or(Vec::new(), path_numbers),
        Prop::Radius => look
            .radius
            .as_ref()
            .map_or(vec![0.0; 8], |r| r.0.iter().flat_map(|v| num(*v)).collect()),
        Prop::Ink => paint("ink"),
        // 墨色直接跟着走，不另外过渡，变色时和字同步
        Prop::Fill => match &look.fill {
            Some(Paint::Flat(expr)) if expr != "ink" => paint(expr),
            Some(Paint::Gradient { stops, .. }) => stops
                .iter()
                .flat_map(|stop| match stop {
                    Stop::At(_, expr) | Stop::Even(expr) => paint(expr),
                })
                .collect(),
            Some(_) => Vec::new(),
            None => vec![0.0; 4],
        },
        Prop::Stroke => match look.stroke.as_deref() {
            Some("ink") => Vec::new(),
            Some(expr) => paint(expr),
            None => vec![0.0; 4],
        },
        Prop::Shadow => look.shadow.as_ref().map_or(Vec::new(), |name| {
            let list = cx
                .skin
                .shadows
                .get(name)
                .unwrap_or_else(|| panic!("没有这种投影：{name}"));
            let numbers = |(x, y, blur, spread, c): &(f32, f32, f32, f32, String)| {
                [vec![*x, *y, *blur, *spread], paint(c)].concat()
            };
            list.get(cx.dark).iter().flat_map(numbers).collect()
        }),
        Prop::Trim => {
            let driven = look
                .trim
                .iter()
                .flatten()
                .any(|v| matches!(v, Value::By { .. }));
            // 一头顶到端点时，当成整整一条在往外滑，露在外面的不画：这样从「剩下的」变成「学过的」是滑过去的
            let ends = match ends(look, cx) {
                [0.0, to] => [to - 1.0, to],
                [from, 1.0] => [from, from + 1.0],
                ends => ends,
            };
            return (ends.to_vec(), driven);
        }
        Prop::Opacity => return value(&look.opacity, 1.0),
        Prop::X => return value(&look.x, 0.0),
        Prop::Y => return value(&look.y, 0.0),
        Prop::Scale => return value(&look.scale, 1.0),
        Prop::ScaleX => return value(&look.scale_x, 1.0),
        Prop::Rotate => return value(&look.rotate, 0.0),
        // 长度是 0 的一段，圆头还会剩一个点，所以淡掉；跟着秒针走的本来就从一个点开始
        Prop::Cap => {
            let [from, to] = ends(look, cx);
            let gone = from == to && !look.trim.iter().flatten().any(loops);
            vec![if gone { 0.0 } else { 1.0 }]
        }
        // 不能过渡，画的时候直接看 look
        Prop::Clip | Prop::Fade | Prop::Origin => Vec::new(),
    };
    (fixed, false)
}

impl Cx<'_> {
    fn color(&self, name: &str, ink: &str) -> String {
        let colors = &self.reading.colors;
        match name {
            "plan" => colors.plan.to_owned(),
            "accent" => colors.accent.to_owned(),
            "under" => colors.under.to_owned(),
            "ink" => ink.to_owned(),
            _ => {
                let own = self
                    .skin
                    .colors
                    .get(name)
                    .unwrap_or_else(|| panic!("没有这个颜色：{name}"));
                own.get(self.dark).clone()
            }
        }
    }
}

impl Default for Face {
    fn default() -> Self {
        Self {
            family: Family::Display,
            weight: 600,
            size: 14.0,
            tabular: true,
        }
    }
}

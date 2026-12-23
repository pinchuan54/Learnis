//! 把图层树变成要画的东西。
//!
//! 平时分成几张不变的图和几个动作，动作交给系统自己播；有过渡在走时，把这一刻画成一整张图。
//! 坐标都是物理像素，从窗口左上角算起。

use std::cell::Cell;

use super::Face;
use super::format::{Cap, Change, Half, Num, Paint, Prop, Repeat, Side, Stop, Tap, Way};
use super::look::{Rgba, fade};
use super::motion::{Curve, Motion, What};
use super::node::{Cx, Node, Rect, motion, path_numbers};

/// 平移、缩放、旋转：`x' = a*x + c*y + e`，`y' = b*x + d*y + f`
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Affine([f32; 6]);

impl Affine {
    pub const SAME: Self = Self([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);

    pub fn shift(x: f32, y: f32) -> Self {
        Self([1.0, 0.0, 0.0, 1.0, x, y])
    }
    fn zoom(by: f32) -> Self {
        Self([by, 0.0, 0.0, by, 0.0, 0.0])
    }
    /// 围着 `center` 先缩放再转 `degrees` 度
    pub fn around([x, y]: [f32; 2], degrees: f32, [sx, sy]: [f32; 2]) -> Self {
        let (sin, cos) = degrees.to_radians().sin_cos();
        let turn = Self([cos * sx, sin * sx, -sin * sy, cos * sy, 0.0, 0.0]);
        Self::shift(x, y).with(turn).with(Self::shift(-x, -y))
    }
    /// 先做 `first`，再做自己
    pub fn with(self, first: Self) -> Self {
        let [a, b, c, d, e, f] = self.0;
        let [p, q, r, s, t, u] = first.0;
        Self([
            a * p + c * q,
            b * p + d * q,
            a * r + c * s,
            b * r + d * s,
            a * t + c * u + e,
            b * t + d * u + f,
        ])
    }
    pub fn point(&self, [x, y]: [f32; 2]) -> [f32; 2] {
        let [a, b, c, d, e, f] = self.0;
        [a * x + c * y + e, b * x + d * y + f]
    }
    pub fn scale(&self) -> f32 {
        let [a, b, c, d, ..] = self.0;
        (a * d - b * c).abs().sqrt()
    }
    fn degrees(&self) -> f32 {
        self.0[1].atan2(self.0[0]).to_degrees()
    }
    /// 只管方向和长短，不管位置
    fn arrow(&self, [x, y]: [f32; 2]) -> [f32; 2] {
        let [a, b, c, d, ..] = self.0;
        [a * x + c * y, b * x + d * y]
    }
    fn inverse(&self) -> Self {
        let [a, b, c, d, e, f] = self.0;
        let k = 1.0 / (a * d - b * c);
        Self([
            d * k,
            -b * k,
            -c * k,
            a * k,
            (c * f - d * e) * k,
            (b * e - a * f) * k,
        ])
    }
    /// 没有转、没有翻过来，方框变形后还是方框
    fn upright(&self) -> bool {
        let [a, b, c, d, ..] = self.0;
        a > 0.0 && d > 0.0 && b.abs() < 1e-5 && c.abs() < 1e-5
    }
    /// 变形以后刚好装得下它的方框
    fn rect(&self, r: Rect) -> Rect {
        let corners = [
            [r.x, r.y],
            [r.right(), r.y],
            [r.right(), r.bottom()],
            [r.x, r.bottom()],
        ];
        bounds(&[Line {
            points: corners.map(|p| self.point(p)).to_vec(),
            closed: true,
        }])
    }
}

/// 圆角方框。圆角是左上、右上、右下、左下各自的横、纵半径
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Round {
    pub rect: Rect,
    pub radii: [[f32; 2]; 4],
}

impl Round {
    fn placed(&self, m: &Affine) -> Self {
        let scale = m.scale();
        Self {
            rect: m.rect(self.rect),
            radii: self.radii.map(|r| r.map(|v| v * scale)),
        }
    }

    /// 四边都往外 `by`；直角还是直角
    fn grow(mut self, by: f32) -> Self {
        self.rect = self.rect.grow(by);
        self.radii
            .iter_mut()
            .flatten()
            .filter(|r| **r > 0.0)
            .for_each(|r| *r = (*r + by).max(0.0));
        self
    }

    /// 转了、翻过来以后的一圈边
    pub fn outline(&self, m: &Affine) -> Vec<Line> {
        let r = &self.rect;
        let corners = [
            (r.x, r.y, 1.0, 1.0),
            (r.right(), r.y, -1.0, 1.0),
            (r.right(), r.bottom(), -1.0, -1.0),
            (r.x, r.bottom(), 1.0, -1.0),
        ];
        let corner =
            |((x, y, right, down), [rx, ry], quarter): ((f32, f32, f32, f32), [f32; 2], f32)| {
                let count = ((rx + ry).sqrt() * 2.0).ceil().max(1.0);
                (0..=count as usize).map(move |i| {
                    let (sin, cos) =
                        ((quarter + i as f32 / count) * std::f32::consts::FRAC_PI_2).sin_cos();
                    m.point([x + right * rx + cos * rx, y + down * ry + sin * ry])
                })
            };
        let all = corners
            .into_iter()
            .zip(self.radii)
            .zip([2.0, 3.0, 0.0, 1.0]);
        vec![Line {
            points: all
                .flat_map(|((at, radii), quarter)| corner((at, radii, quarter)))
                .collect(),
            closed: true,
        }]
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Fill {
    Flat(Rgba),
    /// 往下或从中心往外的渐变。`from` 把窗口里的点换算到它铺满的方框里，两边都是 0 ~ 1
    Gradient {
        out: bool,
        from: Affine,
        stops: Vec<(f32, Rgba)>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub enum Draw {
    Box(Round, Fill),
    /// 方框的投影，只画在 `hole` 外面
    Shadow {
        of: Round,
        sigma: f32,
        color: Rgba,
        hole: Round,
    },
    /// 图形的投影；`whole` 是图形自己也画上
    Drop {
        of: Vec<Draw>,
        shift: [f32; 2],
        sigma: f32,
        color: Rgba,
        whole: bool,
    },
    /// 圆上的一段，从 12 点起顺时针，`span` 是第几圈到第几圈
    Arc {
        center: [f32; 2],
        radius: f32,
        thick: f32,
        span: [f32; 2],
        round: bool,
        color: Rgba,
    },
    Area {
        lines: Vec<Line>,
        fill: Fill,
    },
    Stroke {
        lines: Vec<Line>,
        thick: f32,
        round: bool,
        color: Rgba,
    },
    /// 一个字：`at` 是基线的起点，`slide` 是滚动途中又往下移了多少，`clip` 是左右能露到哪
    Glyph {
        face: Face,
        ch: char,
        at: [f32; 2],
        slide: f32,
        clip: [f32; 2],
        color: Rgba,
    },
    Group(Group),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub points: Vec<[f32; 2]>,
    pub closed: bool,
}

/// 这些点占多大地方
pub fn bounds(lines: &[Line]) -> Rect {
    let mut all = lines.iter().flat_map(|line| &line.points);
    let Some(&[x, y]) = all.next() else {
        return Rect::default();
    };
    all.fold(
        Rect {
            x,
            y,
            w: 0.0,
            h: 0.0,
        },
        |r, &[x, y]| {
            r.union(Rect {
                x,
                y,
                w: 0.0,
                h: 0.0,
            })
        },
    )
}

#[derive(Debug, Clone, PartialEq)]
pub enum Mask {
    /// 圆角方框以外不显示
    Clip(Round),
    /// 沿 `along` 的方向（和坐标点乘），从 `from` 到 `to` 渐渐显出来
    Ramp { along: [f32; 2], from: f32, to: f32 },
}

/// 里面的东西合成一张再处理
#[derive(Debug, Clone, PartialEq)]
pub struct Group {
    pub masks: Vec<Mask>,
    pub opacity: f32,
    /// 只留形状，涂成黑的
    pub black: bool,
    pub motions: Vec<Motion>,
    /// 缩放、旋转、翻牌围着哪里
    pub center: [f32; 2],
    /// 翻牌从多远看过来，和现在翻了多少度
    pub depth: f32,
    pub angle: f32,
    /// 隔一小会儿就要重画，单独占一张图
    pub apart: bool,
    /// 里面是按几倍大画的，摆的时候要缩回去
    pub zoom: f32,
    pub kids: Vec<Draw>,
}

impl Default for Group {
    fn default() -> Self {
        Self {
            masks: Vec::new(),
            opacity: 1.0,
            black: false,
            motions: Vec::new(),
            center: [0.0; 2],
            depth: 0.0,
            angle: 0.0,
            apart: false,
            zoom: 1.0,
            kids: Vec::new(),
        }
    }
}

impl Group {
    fn moves(&self) -> bool {
        let inside = |draw: &Draw| matches!(draw, Draw::Group(group) if group.moves());
        !self.motions.is_empty() || self.apart || self.kids.iter().any(inside)
    }

    /// 什么都没做的组直接摊开
    fn put(self, out: &mut Vec<Draw>) {
        if self.kids.is_empty() || self.opacity <= 0.0 {
            return;
        }
        let plain = Self {
            kids: Vec::new(),
            center: self.center,
            depth: self.depth,
            ..Self::default()
        };
        if (Self {
            kids: Vec::new(),
            ..self.clone()
        }) == plain
        {
            out.extend(self.kids);
        } else {
            out.push(Draw::Group(self));
        }
    }
}

/// 交给系统的一块
#[derive(Debug, Clone, PartialEq)]
pub enum Piece {
    /// 一张不变的图
    Picture(Vec<Draw>),
    /// 里面的东西一起动
    Moving { group: Group, kids: Vec<Piece> },
}

/// 挨着的、不动的合成一张图，在动的单独成组。裁剪、渐隐、变淡的里面有东西在动时，对里面的每一块分别做：
/// 结果只在抗锯齿的边上差一点，却不用每一帧都合成一整张
pub fn split(draws: Vec<Draw>) -> Vec<Piece> {
    let mut out = Vec::new();
    let mut run = Vec::new();
    let flush = |run: &mut Vec<Draw>, out: &mut Vec<Piece>| {
        if !run.is_empty() {
            out.push(Piece::Picture(std::mem::take(run)));
        }
    };
    for draw in draws {
        let mut group = match draw {
            Draw::Group(group) if group.moves() => group,
            still => {
                run.push(still);
                continue;
            }
        };
        flush(&mut run, &mut out);
        let kids = split(std::mem::take(&mut group.kids));
        if !group.motions.is_empty() || group.apart {
            out.push(Piece::Moving { group, kids });
            continue;
        }
        for kid in kids {
            out.push(match kid {
                Piece::Picture(kids) => Piece::Picture(vec![Draw::Group(Group {
                    kids,
                    ..group.clone()
                })]),
                Piece::Moving {
                    group: mut inner,
                    kids,
                } => {
                    inner.masks.extend_from_slice(&group.masks);
                    inner.opacity *= group.opacity;
                    Piece::Moving { group: inner, kids }
                }
            });
        }
    }
    flush(&mut run, &mut out);
    out
}

/// 画到某一层时，从外面带进来的
#[derive(Clone)]
pub struct Place {
    pub m: Affine,
    pub ink: Rgba,
    /// 换字途中画旧的样子时，显示原来的字
    pub text: Option<String>,
    /// 滚动途中字又往下移了多少
    pub slide: f32,
    /// 动作交给系统播，不用算到这一刻
    pub live: bool,
    /// 已经在一张画布里，不用再对齐
    pub canvas: bool,
    /// `m` 里有几倍是为了画清楚才放大的，摆的时候会缩回去
    pub zoom: f32,
}

pub struct Pen<'a> {
    pub cx: &'a Cx<'a>,
    /// 画出来的东西能用到什么时候
    pub until: Cell<f64>,
    /// 能点的地方
    pub body: Cell<Round>,
    pub taps: std::cell::RefCell<Vec<(Tap, Round)>>,
}

const K0: Curve = Curve::LINEAR;

fn wrap(kids: Vec<Draw>, masks: Vec<Mask>, out: &mut Vec<Draw>) {
    Group {
        masks,
        kids,
        ..Group::default()
    }
    .put(out);
}

impl Pen<'_> {
    fn by(&self, until: f64) {
        self.until.set(self.until.get().min(until));
    }

    /// 让 `draw` 画的东西按 `motions` 动：平时写成动作交给系统，逐帧画的时候直接算到这一刻
    fn moved(
        &self,
        motions: Vec<Motion>,
        center: [f32; 2],
        depth: f32,
        place: &Place,
        out: &mut Vec<Draw>,
        draw: &dyn Fn(&Place, &mut Vec<Draw>),
    ) {
        let mut group = Group {
            center,
            depth,
            ..Group::default()
        };
        let mut place = place.clone();
        if place.live {
            // 系统转的、放大的是一张现成的图，按原大画边缘会变软；画大一倍再缩回来就和重画一样清楚
            if (motions.iter()).any(|motion| matches!(motion.what, What::Rotate | What::Scale)) {
                group.zoom = 2.0;
                place.zoom *= group.zoom;
                place.m = Affine::zoom(group.zoom).with(place.m);
            }
            group.motions = motions;
        } else {
            for motion in &motions {
                let v = motion.at(self.cx.now);
                let around = |degrees, scale| Affine::around(center, degrees, scale);
                let m = match motion.what {
                    What::X => Affine::shift(v, 0.0),
                    What::Y => Affine::shift(0.0, v),
                    What::Scale => around(0.0, [v, v]),
                    What::ScaleX => around(0.0, [v, 1.0]),
                    What::Rotate => around(v, [1.0, 1.0]),
                    What::Opacity | What::Turn => Affine::SAME,
                };
                place.m = m.with(place.m);
                match motion.what {
                    What::Y => place.slide += v,
                    What::Opacity => group.opacity *= v,
                    What::Turn => group.angle = v,
                    _ => {}
                }
            }
        }
        draw(&place, &mut group.kids);
        group.put(out);
    }

    /// 画一层和它里面的。`rect` 是没变形时的位置；`pivot` 换掉缩放的中心，从左上角算起（最外层用）
    pub fn node(
        &self,
        node: &Node,
        rect: Rect,
        pivot: Option<[f32; 2]>,
        place: &Place,
        out: &mut Vec<Draw>,
    ) {
        if !node.on {
            return;
        }
        let (cx, k) = (self.cx, self.cx.k);
        // 一段线跟着秒针变长：没有现成的动作可用，隔一小会儿重画一次
        let redraw = place.live && node.looping(Prop::Trim).is_some();
        if redraw {
            self.by(cx.now + 1.0 / 12.0);
        }
        let mut place = Place {
            live: place.live && !redraw,
            ..place.clone()
        };

        let scale = place.m.scale();
        let mut motions = Vec::new();
        let mut take =
            |prop, what, rest: f32, px: &dyn Fn(Num) -> f32, unit: f32| match node.looping(prop) {
                Some(value) if !cx.calm => {
                    motions.push(motion(value, what, cx, &|v| px(v) * unit));
                    rest
                }
                _ => node.get(prop, cx.now).map_or(rest, |v| {
                    px(Num {
                        px: v[0],
                        part: v[1],
                    })
                }),
            };
        let plain = |v: Num| v.px;
        let x = take(
            Prop::X,
            What::X,
            0.0,
            &|v| v.px * k + v.part * rect.w,
            scale,
        );
        let y = take(
            Prop::Y,
            What::Y,
            0.0,
            &|v| v.px * k + v.part * rect.h,
            scale,
        );
        let size = take(Prop::Scale, What::Scale, 1.0, &plain, 1.0);
        let wide = take(Prop::ScaleX, What::ScaleX, 1.0, &plain, 1.0);
        let turn = take(Prop::Rotate, What::Rotate, 0.0, &plain, 1.0) + node.turned;
        let opacity = take(Prop::Opacity, What::Opacity, 1.0, &plain, 1.0);
        if opacity <= 0.0 {
            return;
        }
        // 放大、转动的，左上角先对齐到整像素，和浏览器一样
        let turning = motions
            .iter()
            .any(|motion| matches!(motion.what, What::Scale | What::ScaleX | What::Rotate));
        let mut rect = rect;
        if !place.canvas && (turning || [turn, size - 1.0, wide - 1.0] != [0.0; 3]) {
            (rect.x, rect.y) = (rect.x.round(), rect.y.round());
        }
        let [ox, oy] = node.look.origin.unwrap_or([0.5; 2]);
        let [ox, oy] = pivot.unwrap_or([rect.w * ox, rect.h * oy]);
        let center = [rect.x + ox, rect.y + oy];
        let moved = Affine::shift(x, y).with(Affine::around(center, turn, [size * wide, size]));
        if moved != Affine::SAME {
            place.m = place.m.with(moved);
        }
        let center = place.m.point(center);
        if node.canvas && rect.w > 0.0 && rect.h > 0.0 {
            // 画布的四条边都取整，里面跟着挪、缩放一点点
            let whole = rect.snap();
            let fit = Affine([
                whole.w / rect.w,
                0.0,
                0.0,
                whole.h / rect.h,
                whole.x,
                whole.y,
            ]);
            place.m = place.m.with(fit).with(Affine::shift(-rect.x, -rect.y));
            place.canvas = true;
        }
        if let Some(tap) = node.layer.own.tap {
            let m = Affine::zoom(1.0 / place.zoom).with(place.m);
            let area = self.round(node, rect).placed(&m);
            self.taps.borrow_mut().push((tap, area));
        }
        if pivot.is_some() {
            self.body.set(self.round(node, rect).placed(&place.m));
        }

        // 整层换字的也单独一张，别处变了它不用重画
        let card = place.live
            && node
                .layer
                .own
                .change
                .as_ref()
                .is_some_and(|change| change.each.is_none());
        let mut group = Group {
            opacity: opacity.min(1.0),
            apart: redraw || card,
            ..Group::default()
        };
        self.moved(
            motions,
            center,
            0.0,
            &place,
            &mut group.kids,
            &|place, out| self.change(node, rect, place, out),
        );
        group.put(out);
    }

    /// 整层一起换字的，正在换就播，不然照常画
    fn change(&self, node: &Node, rect: Rect, place: &Place, out: &mut Vec<Draw>) {
        let change = node
            .layer
            .own
            .change
            .as_ref()
            .filter(|change| change.each.is_none());
        let Some(change) = change else {
            return self.body(node, rect, place, out);
        };
        let turn = node
            .turn
            .as_ref()
            .filter(|turn| self.cx.now < turn.since + length(change));
        match turn {
            Some(turn) => self.play(
                change,
                turn.since,
                rect,
                0.0,
                place,
                out,
                &|side, place, out| {
                    let text = (side == Side::Old)
                        .then(|| turn.was.clone())
                        .or(place.text.clone());
                    self.body(
                        node,
                        rect,
                        &Place {
                            text,
                            ..place.clone()
                        },
                        out,
                    );
                },
            ),
            None if change.rest => self.body(node, rect, place, out),
            None => {}
        }
    }

    /// 播一遍换字。`picture` 画旧的或新的样子
    #[allow(clippy::too_many_arguments)]
    fn play(
        &self,
        change: &Change,
        since: f64,
        rect: Rect,
        nudge: f32,
        place: &Place,
        out: &mut Vec<Draw>,
        picture: &dyn Fn(Side, &Place, &mut Vec<Draw>),
    ) {
        let (seconds, dir) = (length(change), f32::from(self.cx.reading.dir));
        self.by(since + seconds);
        let scale = place.m.scale();
        for part in &change.parts {
            let motion = |what, keys| Motion {
                what,
                keys,
                seconds,
                start: since,
                forever: false,
            };
            let [from, to] = part.time.map(|t| t / seconds as f32);
            // 只在自己那段时间里动，前后停在两头；outside 是那段时间以外的值
            let keys = |[a, b]: [f32; 2], outside: Option<f32>| {
                let mut keys = vec![(from, a, K0), (to, b, part.ease)];
                if from > 0.0 {
                    let before = outside.unwrap_or(a);
                    keys.splice(0..0, [(0.0, before, K0), (from, before, K0)]);
                }
                if to < 1.0 {
                    let after = outside.unwrap_or(b);
                    keys.extend([(to, after, K0), (1.0, after, K0)]);
                }
                keys
            };
            let mut cell = rect;
            if let Some(half) = part.half {
                cell.h /= 2.0;
                // 数字变小时上下镜像着播
                if (half == Half::Top) != (dir > 0.0) {
                    cell.y += cell.h;
                }
            }
            let mut motions = Vec::new();
            if let Some(y) = part.y {
                let y = y.map(|v| ((v.part * cell.h + v.px * self.cx.k) * dir + nudge) * scale);
                motions.push(motion(What::Y, keys(y, None)));
            }
            if let Some(turn) = part.turn {
                motions.push(motion(What::Turn, keys(turn.map(|v| v * dir), None)));
            }
            if part.opacity.is_some() || from > 0.0 || to < 1.0 {
                motions.push(motion(
                    What::Opacity,
                    keys(part.opacity.unwrap_or([1.0; 2]), Some(0.0)),
                ));
            }
            let center = place
                .m
                .point([rect.x + rect.w / 2.0, rect.y + rect.h / 2.0]);
            let depth = change.perspective.unwrap_or(0.0) * self.cx.k * scale;
            self.moved(motions, center, depth, place, out, &|place, out| {
                let mut kids = Vec::new();
                picture(part.show, place, &mut kids);
                if part.half.is_some() {
                    let clip = Mask::Clip(Round {
                        rect: place.m.rect(cell.snap()),
                        radii: [[0.0; 2]; 4],
                    });
                    wrap(std::mem::take(&mut kids), vec![clip], &mut kids);
                }
                let dark = Group {
                    black: true,
                    kids: kids.clone(),
                    ..Group::default()
                };
                out.extend(kids);
                if let Some(shade) = part.shade {
                    let shade = motion(What::Opacity, keys(shade, None));
                    self.moved(vec![shade], center, 0.0, place, out, &|_, out| {
                        out.push(Draw::Group(dark.clone()))
                    });
                }
            });
        }
    }

    /// 这一层自己的样子，和里面的
    fn body(&self, node: &Node, rect: Rect, place: &Place, out: &mut Vec<Draw>) {
        let (cx, look) = (self.cx, &node.look);
        let ink = node.rgba(Prop::Ink, cx.now).unwrap_or(place.ink);
        let place = &Place {
            ink,
            ..place.clone()
        };
        let mut all = Vec::new();
        if look.path.is_some() || look.circle.is_some() {
            self.shape(node, rect, place, &mut all);
        } else if let Some(Repeat::Row { x }) = node.layer.own.repeat {
            self.tile(node, rect, x.abs() * cx.k, place, &mut all);
        } else {
            self.backdrop(node, rect, place, &mut all);
        }
        if node.layer.own.text.is_some() {
            self.text(node, rect, place, &mut all);
        }
        let mut kids = Vec::new();
        for (kid, mut at) in node.kids.iter().zip(node.arrange(rect, cx)) {
            // 铺满父层的小方块按父层的边排
            if matches!(kid.layer.own.repeat, Some(Repeat::Row { .. })) {
                at = rect;
            }
            self.node(kid, at, None, place, &mut kids);
        }
        if look.clip == Some(true) {
            wrap(
                kids,
                vec![Mask::Clip(self.round(node, rect).placed(&place.m))],
                &mut all,
            );
        } else {
            all.extend(kids);
        }
        let mut ramps = Vec::new();
        let area = place.m.rect(rect.snap());
        for (size, from, inward) in [
            (look.fade.map(|fade| fade.left), area.x, 1.0),
            (look.fade.map(|fade| fade.right), area.right(), -1.0),
        ] {
            let size = size.map_or(0.0, |v| (v.px * cx.k + v.part * rect.w) * place.m.scale());
            if size > 0.0 {
                ramps.push(Mask::Ramp {
                    along: [1.0, 0.0],
                    from,
                    to: from + size * inward,
                });
            }
        }
        wrap(all, ramps, out);
    }

    /// 方框取整后的样子。圆角按取整前的大小算
    fn round(&self, node: &Node, rect: Rect) -> Round {
        let radii = node.get(Prop::Radius, self.cx.now).unwrap_or(vec![0.0; 8]);
        let corner = |i: usize, side: f32| radii[i * 2] * self.cx.k + radii[i * 2 + 1] * side;
        let mut radii: [[f32; 2]; 4] =
            std::array::from_fn(|i| [corner(i, rect.w), corner(i, rect.h)]);
        // 挨着的两个角加起来比边还长时，一起缩小
        for rect in [rect, rect.snap()] {
            let sums = [
                (rect.w, radii[0][0] + radii[1][0]),
                (rect.w, radii[3][0] + radii[2][0]),
                (rect.h, radii[0][1] + radii[3][1]),
                (rect.h, radii[1][1] + radii[2][1]),
            ];
            let fit = sums
                .iter()
                .filter(|(_, sum)| *sum > 0.0)
                .map(|(side, sum)| side / sum)
                .fold(1.0, f32::min);
            radii.iter_mut().flatten().for_each(|r| *r *= fit);
        }
        Round {
            rect: rect.snap(),
            radii,
        }
    }

    /// 填什么。渐变铺满 `rect`，再跟着 `m` 变形
    fn paint(&self, node: &Node, rect: Rect, m: &Affine, ink: Rgba) -> Option<Fill> {
        let paint = node.look.fill.as_ref()?;
        let colors = node.get(Prop::Fill, self.cx.now).unwrap_or(ink.to_vec());
        Some(match paint {
            Paint::Flat(_) => Fill::Flat(colors.try_into().expect("颜色有四个分量")),
            Paint::Gradient { to, stops } => {
                let last = (stops.len() - 1).max(1) as f32;
                let stop = |(i, (stop, c)): (usize, (&Stop, &[f32]))| {
                    let at = if let Stop::At(at, _) = stop {
                        *at
                    } else {
                        i as f32 / last
                    };
                    (at, c.try_into().expect("颜色有四个分量"))
                };
                let stops = stops
                    .iter()
                    .zip(colors.chunks(4))
                    .enumerate()
                    .map(stop)
                    .collect();
                let from = m
                    .with(Affine([rect.w, 0.0, 0.0, rect.h, rect.x, rect.y]))
                    .inverse();
                Fill::Gradient {
                    out: *to == Way::Out,
                    from,
                    stops,
                }
            }
        })
    }

    /// 投影和底色
    fn backdrop(&self, node: &Node, rect: Rect, place: &Place, out: &mut Vec<Draw>) {
        let m = &place.m;
        let body = self.round(node, rect);
        let fill = self
            .paint(node, rect.snap(), m, place.ink)
            .filter(|_| rect.w > 0.0);
        // 底色不透明时投影往里多垫一个像素，边上不会透出一圈缝
        let solid = matches!(fill, Some(Fill::Flat(color)) if color[3] == 1.0);
        let hole = body.placed(m).grow(if solid { -1.0 } else { 0.0 });
        let shadows = node.get(Prop::Shadow, self.cx.now).unwrap_or_default();
        for shadow in shadows.chunks(8).rev() {
            let (shift, sigma, color) = self.shadow(shadow, m);
            let of = body.grow(shadow[3] * self.cx.k);
            out.push(if m.upright() {
                let mut of = of.placed(m);
                (of.rect.x, of.rect.y) = (of.rect.x + shift[0], of.rect.y + shift[1]);
                Draw::Shadow {
                    of,
                    sigma,
                    color,
                    hole,
                }
            } else {
                let of = vec![Draw::Area {
                    lines: of.outline(m),
                    fill: Fill::Flat([0.0, 0.0, 0.0, 1.0]),
                }];
                Draw::Drop {
                    of,
                    shift,
                    sigma,
                    color,
                    whole: false,
                }
            });
        }
        out.extend(fill.map(|fill| match m.upright() {
            true => Draw::Box(body.placed(m), fill),
            false => Draw::Area {
                lines: body.outline(m),
                fill,
            },
        }));
    }

    /// 投影挪多少、多糊、什么颜色
    fn shadow(&self, shadow: &[f32], m: &Affine) -> ([f32; 2], f32, Rgba) {
        let k = self.cx.k;
        let shift = m.arrow([shadow[0] * k, shadow[1] * k]);
        (
            shift,
            shadow[2] * k * m.scale() / 2.0,
            [shadow[4], shadow[5], shadow[6], shadow[7]],
        )
    }

    /// 横着铺满父层的小方块，取整照浏览器的来：横着从取整后的左边算起，位置留着小数，宽四舍五入（正好一半舍去）；
    /// 竖着上边和高都四舍五入
    fn tile(&self, node: &Node, rect: Rect, step: f32, place: &Place, out: &mut Vec<Draw>) {
        let (cx, area) = (self.cx, rect.snap());
        let side = |prop| node.one(prop, cx.now).unwrap_or(0.0) * cx.k;
        let (w, h) = (side(Prop::Width), side(Prop::Height));
        let Some(fill) = self.paint(node, area, &place.m, place.ink) else {
            return;
        };
        let y = (rect.bottom() - side(Prop::Bottom) - h).round();
        let mut x = area.x + rect.w - w;
        while x > area.x - w {
            let one = Rect {
                x,
                y,
                w: (w - 0.5).ceil(),
                h: h.round(),
            };
            out.push(Draw::Box(
                Round {
                    rect: place.m.rect(one.intersect(area)),
                    radii: [[0.0; 2]; 4],
                },
                fill.clone(),
            ));
            x -= step;
        }
    }

    /// 图形：路径或圆，填色、描边、只画一段
    fn shape(&self, node: &Node, rect: Rect, place: &Place, out: &mut Vec<Draw>) {
        let (cx, look) = (self.cx, &node.look);
        let origin = Affine::shift(rect.x, rect.y);
        let k = node
            .one(Prop::Box, cx.now)
            .map_or(cx.k, |size| rect.w / size);
        let m = place
            .m
            .with(origin)
            .with(Affine([k, 0.0, 0.0, k, 0.0, 0.0]));
        let thick = node.one(Prop::Thick, cx.now).unwrap_or(1.0) * m.scale();
        let round = look.cap == Some(Cap::Round);
        let span = node.trim(cx).unwrap_or([0.0, 1.0]);
        let shown = node.one(Prop::Cap, cx.now).unwrap_or(1.0);
        let color = look
            .stroke
            .as_ref()
            .map(|_| node.rgba(Prop::Stroke, cx.now).unwrap_or(place.ink));
        let color = color.map(|color| fade(color, shown));

        let mut all = Vec::new();
        if let Some(circle) = node.one(Prop::Circle, cx.now) {
            let radius = circle * m.scale();
            let center = place.m.with(origin).point([rect.w / 2.0, rect.h / 2.0]);
            let area = Rect {
                x: rect.x + rect.w / 2.0,
                y: rect.y + rect.h / 2.0,
                w: 0.0,
                h: 0.0,
            }
            .grow(circle * k);
            if let Some(fill) = self.paint(node, area, &place.m, place.ink) {
                let rect = Rect {
                    x: center[0],
                    y: center[1],
                    w: 0.0,
                    h: 0.0,
                }
                .grow(radius);
                all.push(Draw::Box(
                    Round {
                        rect,
                        radii: [[radius; 2]; 4],
                    },
                    fill,
                ));
            }
            if let Some(color) = color {
                let from = m.degrees() / 360.0;
                all.push(Draw::Arc {
                    center,
                    radius,
                    thick,
                    span: span.map(|v| v + from),
                    round,
                    color,
                });
            }
        } else if let Some(path) = &look.path {
            let numbers = node
                .get(Prop::Path, cx.now)
                .unwrap_or_else(|| path_numbers(path));
            // 渐变铺满图形自己的外框，不是整层
            let area = bounds(&lines(path, &numbers, &Affine::SAME));
            let lines = lines(path, &numbers, &m);
            if let Some(fill) = self.paint(node, area, &m, place.ink) {
                all.push(Draw::Area {
                    lines: lines.clone(),
                    fill,
                });
            }
            if let Some(color) = color {
                let lines = lines.iter().map(|line| line.part(span)).collect();
                all.push(Draw::Stroke {
                    lines,
                    thick,
                    round,
                    color,
                });
            }
        }
        // 后一层投影连前一层一起投
        for shadow in node.get(Prop::Shadow, cx.now).unwrap_or_default().chunks(8) {
            let (shift, sigma, color) = self.shadow(shadow, &place.m);
            all = vec![Draw::Drop {
                of: all,
                shift,
                sigma,
                color,
                whole: true,
            }];
        }
        out.extend(all);
    }

    fn text(&self, node: &Node, rect: Rect, place: &Place, out: &mut Vec<Draw>) {
        let (cx, own) = (self.cx, &node.layer.own);
        let (Some(text), Some(face)) = (&own.text, node.face(cx)) else {
            return;
        };
        let (ascent, descent) = cx.fonts.rise(&face);
        // 和浏览器一致：整行的上边先取整，行距多出来的一半往下取整
        let base = rect.y.round() + ((rect.h - ascent - descent) / 2.0).floor() + ascent;
        let scale = place.m.scale();
        let glyph = |ch: char, x: f32, clip: [f32; 2], place: &Place, out: &mut Vec<Draw>| {
            let lift = text.lift.get(&ch).unwrap_or(&0.0) * face.size;
            let [x, y] = place.m.point([x, base - lift]);
            let clip = clip.map(|x| place.m.point([x, 0.0])[0]);
            let face = Face {
                size: face.size * scale,
                ..face
            };
            out.push(Draw::Glyph {
                face,
                ch,
                at: [x, y - place.slide],
                slide: place.slide,
                clip,
                color: place.ink,
            });
        };
        let mut x = rect.x + node.pads(cx)[0];
        let Some(change) = own.change.as_ref().filter(|change| change.each.is_some()) else {
            for ch in place.text.as_ref().unwrap_or(&node.text).chars() {
                glyph(ch, x, [f32::MIN, f32::MAX], place, out);
                x += node.advance(&face, ch, cx);
            }
            return;
        };
        let nudge = rect.h - rect.h.round();
        for slot in &node.slots {
            let (w, opacity) = node.cell(slot, &face, cx);
            let cell = Rect { x, w, ..rect };
            let clip = [cell.snap().x, cell.snap().right()];
            let rolling = slot.was.filter(|_| cx.now < slot.since + length(change));
            if let Some(was) = rolling {
                let mut kids = Vec::new();
                self.play(
                    change,
                    slot.since,
                    cell,
                    nudge,
                    place,
                    &mut kids,
                    &|side, place, out| {
                        glyph(
                            if side == Side::Old { was } else { slot.ch },
                            x,
                            clip,
                            place,
                            out,
                        );
                    },
                );
                let (top, size) = (place.m.point([0.0, rect.y])[1], rect.h * scale);
                let ramp = |from, to| Mask::Ramp {
                    along: [0.0, 1.0],
                    from,
                    to,
                };
                let fade = change.fade * size;
                let ends = vec![ramp(top, top + fade), ramp(top + size, top + size - fade)];
                wrap(kids, if fade > 0.0 { ends } else { Vec::new() }, out);
            } else {
                let mut kids = Vec::new();
                glyph(slot.ch, x, clip, place, &mut kids);
                // 每一格单独一张图，别的格子换字时它不用重画
                Group {
                    opacity,
                    kids,
                    apart: place.live,
                    ..Group::default()
                }
                .put(out);
            }
            x += w;
        }
    }
}

/// 换一次字要多久
pub fn length(change: &Change) -> f64 {
    f64::from(
        change
            .parts
            .iter()
            .map(|part| part.time[1])
            .fold(0.0, f32::max),
    )
}

/// 路径变成一段段直线，已经换算到窗口里
fn lines(path: &str, numbers: &[f32], m: &Affine) -> Vec<Line> {
    let mut out: Vec<Line> = Vec::new();
    let mut numbers = numbers.chunks_exact(2).map(|p| m.point([p[0], p[1]]));
    let mut next = || numbers.next().expect("路径里少了数");
    for op in path.chars().filter(char::is_ascii_uppercase) {
        if op == 'M' {
            out.push(Line {
                points: vec![next()],
                closed: false,
            });
            continue;
        }
        let line = out.last_mut().expect("路径从 M 开始");
        match op {
            'L' => line.points.push(next()),
            'C' => {
                let a = line.points[line.points.len() - 1];
                let [b, c, d] = [next(), next(), next()];
                let size = (b[0] - a[0]).hypot(b[1] - a[1])
                    + (c[0] - b[0]).hypot(c[1] - b[1])
                    + (d[0] - c[0]).hypot(d[1] - c[1]);
                let count = (size.sqrt() * 2.0).ceil().max(2.0) as usize;
                line.points.extend((1..=count).map(|i| {
                    let t = i as f32 / count as f32;
                    let u = 1.0 - t;
                    let w = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
                    [0, 1].map(|i| a[i] * w[0] + b[i] * w[1] + c[i] * w[2] + d[i] * w[3])
                }));
            }
            'Z' => line.closed = true,
            _ => panic!("路径里只能用 M L C Z：{op}"),
        }
    }
    out
}

impl Line {
    /// 按长度截出其中一段
    fn part(&self, [from, to]: [f32; 2]) -> Self {
        if from <= 0.0 && to >= 1.0 {
            return self.clone();
        }
        let mut points = self.points.clone();
        if self.closed {
            points.push(points[0]);
        }
        let step = |p: &[[f32; 2]]| (p[1][0] - p[0][0]).hypot(p[1][1] - p[0][1]);
        let total: f32 = points.windows(2).map(step).sum();
        let (from, to) = (from * total, to * total);
        let mut out = Vec::new();
        let mut at = 0.0;
        for pair in points.windows(2) {
            let size = step(pair);
            let point =
                |d: f32| [0, 1].map(|i| pair[0][i] + (pair[1][i] - pair[0][i]) * (d - at) / size);
            if size > 0.0 && at + size >= from && at <= to {
                if out.is_empty() {
                    out.push(point(from.max(at)));
                }
                out.push(point(to.min(at + size)));
            }
            at += size;
        }
        Self {
            points: out,
            closed: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dot(x: f32) -> Draw {
        let rect = Rect {
            x,
            y: 0.0,
            w: 1.0,
            h: 1.0,
        };
        let radii = [[0.0; 2]; 4];
        Draw::Box(Round { rect, radii }, Fill::Flat([1.0; 4]))
    }

    fn apart() -> Group {
        Group {
            apart: true,
            opacity: 0.5,
            ..Group::default()
        }
    }

    fn group(group: Group, kids: Vec<Draw>) -> Draw {
        Draw::Group(Group { kids, ..group })
    }

    #[test]
    fn still_neighbours_share_a_picture() {
        let draws = vec![dot(0.0), dot(1.0), group(apart(), vec![dot(2.0)]), dot(3.0)];
        let moving = Piece::Moving {
            group: apart(),
            kids: vec![Piece::Picture(vec![dot(2.0)])],
        };
        let want = [
            Piece::Picture(vec![dot(0.0), dot(1.0)]),
            moving,
            Piece::Picture(vec![dot(3.0)]),
        ];
        assert_eq!(split(draws), want);
    }

    /// 裁剪、变淡的里面有在动的：里面的每一块各做一遍
    #[test]
    fn masks_apply_to_every_piece_inside() {
        let outer = Group {
            masks: vec![Mask::Clip(Round::default())],
            opacity: 0.5,
            ..Group::default()
        };
        let still = group(outer.clone(), vec![dot(0.0), dot(1.0)]);
        assert_eq!(split(vec![still.clone()]), [Piece::Picture(vec![still])]);

        let kids = vec![dot(0.0), group(apart(), vec![dot(1.0)])];
        let moving = Piece::Moving {
            group: Group {
                masks: outer.masks.clone(),
                opacity: 0.25,
                ..apart()
            },
            kids: vec![Piece::Picture(vec![dot(1.0)])],
        };
        let want = [
            Piece::Picture(vec![group(outer.clone(), vec![dot(0.0)])]),
            moving,
        ];
        assert_eq!(split(vec![group(outer, kids)]), want);
    }
}

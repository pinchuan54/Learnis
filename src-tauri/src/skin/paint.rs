//! 把 `Draw` 画成像素。只算 CPU，不碰系统，哪个平台都一样。

use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;

use super::Fonts;
use super::draw::{Draw, Fill, Group, Line, Mask, Round, bounds};
use super::look::{Rgba, fade, over};
use super::node::Rect;

/// 一块像素，左上角在窗口的 `(x, y)`；颜色预乘过
pub struct Canvas {
    pub x: i32,
    pub y: i32,
    pub w: usize,
    pub h: usize,
    pub px: Vec<Rgba>,
}

/// 一张灰度图
struct Gray {
    x: i32,
    y: i32,
    w: usize,
    h: usize,
    a: Vec<f32>,
}

/// 往外取整
fn whole(r: Rect) -> (i32, i32, usize, usize) {
    if r.w <= 0.0 || r.h <= 0.0 {
        return (r.x as i32, r.y as i32, 0, 0);
    }
    let (x, y) = (r.x.floor(), r.y.floor());
    (
        x as i32,
        y as i32,
        (r.right().ceil() - x).max(0.0) as usize,
        (r.bottom().ceil() - y).max(0.0) as usize,
    )
}

/// `area` 盖到 `all` 里的哪几列、哪几行。小数加减会差一点点，所以两头都用整数卡住
fn cells(area: Rect, all: Rect) -> [Range<i32>; 2] {
    let side = |from: f32, to: f32, low: f32, high: f32| {
        from.floor().max(low) as i32..to.ceil().min(high) as i32
    };
    [
        side(area.x, area.right(), all.x, all.right()),
        side(area.y, area.bottom(), all.y, all.bottom()),
    ]
}

impl Canvas {
    pub fn new(area: Rect) -> Self {
        let (x, y, w, h) = whole(area);
        Self {
            x,
            y,
            w,
            h,
            px: vec![[0.0; 4]; w * h],
        }
    }

    pub fn area(&self) -> Rect {
        Rect {
            x: self.x as f32,
            y: self.y as f32,
            w: self.w as f32,
            h: self.h as f32,
        }
    }

    /// `area` 里的每个像素叠上 `color(中心的横坐标, 纵坐标)`
    fn blend(&mut self, area: Rect, color: impl Fn(f32, f32) -> Rgba) {
        let [columns, rows] = cells(area, self.area());
        for py in rows {
            let row = (py - self.y) as usize * self.w;
            for px in columns.clone() {
                let c = color(px as f32 + 0.5, py as f32 + 0.5);
                if c[3] > 0.0 {
                    let at = &mut self.px[row + (px - self.x) as usize];
                    *at = over(*at, c);
                }
            }
        }
    }

    fn at(&self, x: i32, y: i32) -> Rgba {
        let (x, y) = (x - self.x, y - self.y);
        let inside = x >= 0 && y >= 0 && (x as usize) < self.w && (y as usize) < self.h;
        if inside {
            self.px[y as usize * self.w + x as usize]
        } else {
            [0.0; 4]
        }
    }

    /// 四个相邻像素之间插值
    fn sample(&self, x: f32, y: f32) -> Rgba {
        let (x, y) = (x - 0.5, y - 0.5);
        let (ix, iy, fx, fy) = (
            x.floor() as i32,
            y.floor() as i32,
            x - x.floor(),
            y - y.floor(),
        );
        let row = |y| -> Rgba {
            let (a, b) = (self.at(ix, y), self.at(ix + 1, y));
            std::array::from_fn(|i| a[i] * (1.0 - fx) + b[i] * fx)
        };
        let (a, b) = (row(iy), row(iy + 1));
        std::array::from_fn(|i| a[i] * (1.0 - fy) + b[i] * fy)
    }
}

impl Gray {
    fn new(area: Rect) -> Self {
        let (x, y, w, h) = whole(area);
        Self {
            x,
            y,
            w,
            h,
            a: vec![0.0; w * h],
        }
    }

    fn fill(area: Rect, cover: impl Fn(f32, f32) -> f32) -> Self {
        let mut out = Self::new(area);
        for (i, a) in out.a.iter_mut().enumerate() {
            *a = cover(
                out.x as f32 + (i % out.w) as f32 + 0.5,
                out.y as f32 + (i / out.w) as f32 + 0.5,
            );
        }
        out
    }

    fn area(&self) -> Rect {
        Rect {
            x: self.x as f32,
            y: self.y as f32,
            w: self.w as f32,
            h: self.h as f32,
        }
    }

    /// 像素中心 `(x, y)` 的值，外面是 0
    fn at(&self, x: f32, y: f32) -> f32 {
        let (x, y) = (x.floor() as i32 - self.x, y.floor() as i32 - self.y);
        let inside = x >= 0 && y >= 0 && (x as usize) < self.w && (y as usize) < self.h;
        if inside {
            self.a[y as usize * self.w + x as usize]
        } else {
            0.0
        }
    }

    /// 高斯模糊；四周要留够 3 倍 `sigma` 的边
    fn blur(&mut self, sigma: f32) {
        let reach = (sigma * 3.0).ceil() as usize;
        let raw: Vec<f32> = (0..=reach * 2)
            .map(|i| (-(i as f32 - reach as f32).powi(2) / (2.0 * sigma * sigma)).exp())
            .collect();
        let sum: f32 = raw.iter().sum();
        for step in [1, self.w] {
            let all = self.a.len();
            let src = std::mem::replace(&mut self.a, vec![0.0; all]);
            // 整块错开几格再乘再加，编译器能一次算好几个；左右两边不是空的，就是留出来不用的，串到上下行也不要紧
            for (i, weight) in raw.iter().map(|weight| weight / sum).enumerate() {
                let (ahead, behind) = (
                    (i * step).saturating_sub(reach * step).min(all),
                    (reach * step).saturating_sub(i * step).min(all),
                );
                let len = all - ahead.max(behind);
                for (to, from) in self.a[behind..][..len].iter_mut().zip(&src[ahead..][..len]) {
                    *to += from * weight;
                }
            }
        }
    }
}

fn span(at: f32, from: f32, to: f32) -> f32 {
    (to.min(at + 0.5) - from.max(at - 0.5)).clamp(0.0, 1.0)
}

/// 离中线 `d` 的像素被 `thick` 粗的线盖住多少
fn band(d: f32, thick: f32) -> f32 {
    span(d, -thick / 2.0, thick / 2.0)
}

impl Round {
    pub fn has(&self, [x, y]: [f32; 2]) -> bool {
        self.cover(x, y) >= 0.5
    }

    /// 盖住中心在 `(x, y)` 的像素多少：直边按面积，圆角按到边的距离，一个像素宽的抗锯齿
    fn cover(&self, x: f32, y: f32) -> f32 {
        let r = &self.rect;
        let (right, low) = (x > r.x + r.w / 2.0, y > r.y + r.h / 2.0);
        let [rx, ry] = self.radii[if low {
            3 - usize::from(right)
        } else {
            usize::from(right)
        }];
        let dx = rx - if right { r.right() - x } else { x - r.x };
        let dy = ry - if low { r.bottom() - y } else { y - r.y };
        if dx <= 0.0 || dy <= 0.0 || rx <= 0.0 || ry <= 0.0 {
            return span(x, r.x, r.right()) * span(y, r.y, r.bottom());
        }
        let distance = if rx == ry {
            dx.hypot(dy) - rx
        } else {
            let near = (dx / rx).hypot(dy / ry);
            near * (near - 1.0) / (dx / rx / rx).hypot(dy / ry / ry)
        };
        (0.5 - distance).clamp(0.0, 1.0)
    }
}

impl Fill {
    fn at(&self, x: f32, y: f32) -> Rgba {
        let (out, [x, y], stops) = match self {
            Self::Flat(color) => return *color,
            Self::Gradient { out, from, stops } => (*out, from.point([x, y]), stops),
        };
        let t = if out {
            (x * 2.0 - 1.0).hypot(y * 2.0 - 1.0)
        } else {
            y
        };
        let next = stops
            .iter()
            .position(|stop| stop.0 >= t)
            .unwrap_or(stops.len() - 1)
            .max(1);
        let ((from, a), (to, b)) = (stops[next - 1], stops[next]);
        let k = if to > from {
            ((t - from) / (to - from)).clamp(0.0, 1.0)
        } else {
            1.0
        };
        std::array::from_fn(|i| a[i] + (b[i] - a[i]) * k)
    }
}

impl Mask {
    fn at(&self, x: f32, y: f32) -> f32 {
        match self {
            Self::Clip(round) => round.cover(x, y),
            Self::Ramp { along, from, to } => {
                ((x * along[0] + y * along[1] - from) / (to - from)).clamp(0.0, 1.0)
            }
        }
    }
}

/// 多边形盖住每个像素多少（精确的面积）：每条边只记它右边多出来的面积，最后从左往右累加
fn area(lines: &[Line]) -> Gray {
    let mut out = Gray::new(bounds(lines).grow(1.0));
    let w = out.w;
    let (left, top) = (out.x as f32, out.y as f32);
    for line in lines {
        let shifted = line.points.iter().map(|[x, y]| [x - left, y - top]);
        let ends = shifted.clone().cycle().skip(1);
        for (a, b) in shifted.zip(ends) {
            // 每一小段都不跨像素
            let cuts = |from: f32, to: f32| {
                let (low, high) = (from.min(to), from.max(to));
                (low.floor() as i32 + 1..high.ceil() as i32)
                    .map(move |v| (v as f32 - from) / (to - from))
            };
            let mut at: Vec<f32> = cuts(a[0], b[0])
                .chain(cuts(a[1], b[1]))
                .chain([0.0, 1.0])
                .collect();
            at.sort_by(f32::total_cmp);
            let point = |t: f32| [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
            for pair in at.windows(2) {
                let ([x0, y0], [x1, y1]) = (point(pair[0]), point(pair[1]));
                let (x, y) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
                let i = y as usize * w + x as usize;
                let part = (y1 - y0) * (x - x.floor());
                out.a[i] += y1 - y0 - part;
                // 正好在右下角的一点，后面没有格子了
                if let Some(next) = out.a.get_mut(i + 1) {
                    *next += part;
                }
            }
        }
    }
    for row in out.a.chunks_mut(w) {
        let mut sum = 0.0;
        for a in row {
            sum += *a;
            *a = sum.abs().min(1.0);
        }
    }
    out
}

/// 描边：`canvas` 里的每个像素看离它最近的那一段
fn stroke(lines: &[Line], thick: f32, round: bool, canvas: Rect) -> Gray {
    let mut out = Gray::new(bounds(lines).grow(thick / 2.0 + 1.0).intersect(canvas));
    let mut near = vec![f32::MAX; out.a.len()];
    for line in lines {
        let count = line.points.len();
        let last = if line.closed {
            count
        } else {
            count.saturating_sub(1)
        };
        for i in 0..last {
            let (a, b) = (line.points[i], line.points[(i + 1) % count]);
            let size = (b[0] - a[0]).hypot(b[1] - a[1]);
            if size == 0.0 && count > 2 {
                continue;
            }
            let (ux, uy) = if size > 0.0 {
                ((b[0] - a[0]) / size, (b[1] - a[1]) / size)
            } else {
                (1.0, 0.0)
            };
            let flat = |end: usize| !round && !line.closed && i == end;
            let ends = Line {
                points: vec![a, b],
                closed: false,
            };
            let near_it = bounds(&[ends]).grow(thick / 2.0 + 1.0);
            let [columns, rows] = cells(near_it, out.area());
            for py in rows {
                for px in columns.clone() {
                    let (dx, dy) = (px as f32 + 0.5 - a[0], py as f32 + 0.5 - a[1]);
                    let (along, across) = (dx * ux + dy * uy, (dx * uy - dy * ux).abs());
                    let past = (-along).max(along - size).max(0.0);
                    let distance = across.hypot(past);
                    let at = (py - out.y) as usize * out.w + (px - out.x) as usize;
                    if distance < near[at] {
                        near[at] = distance;
                        let start = if flat(0) {
                            (along + 0.5).clamp(0.0, 1.0)
                        } else {
                            1.0
                        };
                        let end = if flat(last - 1) {
                            (size - along + 0.5).clamp(0.0, 1.0)
                        } else {
                            1.0
                        };
                        let edge = flat(0) && along < 0.0 || flat(last - 1) && along > size;
                        out.a[at] = band(if edge { across } else { distance }, thick) * start * end;
                    }
                }
            }
        }
    }
    out
}

/// 从 12 点起顺时针的一段弧盖住像素多少
fn arc(
    [cx, cy]: [f32; 2],
    radius: f32,
    thick: f32,
    [from, to]: [f32; 2],
    round: bool,
) -> impl Fn(f32, f32) -> f32 {
    let end = move |turn: f32| (turn * std::f32::consts::TAU).sin_cos();
    let (a, b) = (end(from), end(to));
    move |x, y| {
        let (x, y) = (x - cx, y - cy);
        let ring = band(x.hypot(y) - radius, thick);
        if to - from >= 1.0 {
            return ring;
        }
        // 离两头那条半径多远，在弧那一侧是正的
        let (start, stop) = (x * a.1 + y * a.0, -(x * b.1 + y * b.0));
        let inside = if to - from > 0.5 {
            start.max(stop)
        } else {
            start.min(stop)
        };
        let body = ring * (inside + 0.5).clamp(0.0, 1.0);
        if !round {
            return body;
        }
        let cap = |(sin, cos): (f32, f32)| {
            (thick / 2.0 + 0.5 - (x - sin * radius).hypot(y + cos * radius)).clamp(0.0, 1.0)
        };
        body.max(cap(a)).max(cap(b))
    }
}

fn to_linear(v: f32) -> f32 {
    if v <= 0.040_45 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}
fn to_srgb(v: f32) -> f32 {
    if v <= 0.003_130_8 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    }
}

/// 第几档（0 ~ 7）换成 0 ~ 255
fn level(step: u8) -> u8 {
    step << 5 | step << 2 | step >> 1
}

/// 字的颜色有多亮，分 8 档。浏览器先把三个分量各自分档，再按整数权重合起来
fn light(color: Rgba) -> u8 {
    let k = if color[3] > 0.0 {
        255.0 / color[3]
    } else {
        0.0
    };
    let [r, g, b] = [0, 1, 2].map(|i| u32::from(level((color[i] * k).round() as u8 >> 5)));
    ((r * 54 + g * 183 + b * 19) >> 13) as u8
}

/// 字形的覆盖率按字色调浓淡，和浏览器一样：浅字调亮，深字加粗一点。`boost` 是系统里设的对比度
fn tones(light: u8, boost: f32) -> Vec<f32> {
    let src = f32::from(level(light)) / 255.0;
    let dst = 1.0 - src;
    let (src_line, dst_line) = (to_linear(src), to_linear(dst));
    let tone = |a: u16| {
        let a = f32::from(a) / 255.0;
        let a = a + (1.0 - a) * boost * dst_line * a;
        if (dst - src).abs() < 1.0 / 256.0 {
            a
        } else {
            (to_srgb(src_line * a + dst_line * (1.0 - a)) - dst) / (src - dst)
        }
    };
    (0..256).map(tone).collect()
}

/// 画家：带着字体，和算过的投影
pub struct Painter {
    fonts: Rc<dyn Fonts>,
    shadows: RefCell<HashMap<Vec<u32>, Rc<Gray>>>,
    tones: RefCell<HashMap<u8, Rc<Vec<f32>>>>,
}

impl Painter {
    pub fn new(fonts: Rc<dyn Fonts>) -> Self {
        Self {
            fonts,
            shadows: RefCell::default(),
            tones: RefCell::default(),
        }
    }

    /// 画成一张刚好装得下的图；`window` 以外的不画
    pub fn picture(&self, draws: &[Draw], window: Rect) -> Canvas {
        let mut canvas = Canvas::new(self.bounds(draws).intersect(window));
        self.all(draws, &mut canvas);
        canvas
    }

    pub fn all(&self, draws: &[Draw], canvas: &mut Canvas) {
        for draw in draws {
            self.one(draw, canvas);
        }
    }

    /// 占多大地方
    pub fn bounds(&self, draws: &[Draw]) -> Rect {
        let one = |draw: &Draw| match draw {
            Draw::Box(round, _) => round.rect.grow(0.5),
            Draw::Shadow { of, sigma, .. } => of.rect.grow(sigma * 3.0 + 1.0),
            Draw::Drop {
                of, shift, sigma, ..
            } => {
                let own = self.bounds(of);
                let r = own.grow(sigma * 3.0 + 1.0);
                let r = Rect {
                    x: r.x + shift[0],
                    y: r.y + shift[1],
                    ..r
                };
                r.union(own)
            }
            Draw::Arc {
                center: [x, y],
                radius,
                thick,
                ..
            } => Rect {
                x: *x,
                y: *y,
                w: 0.0,
                h: 0.0,
            }
            .grow(radius + thick / 2.0 + 1.0),
            Draw::Area { lines, .. } => bounds(lines).grow(1.0),
            Draw::Stroke { lines, thick, .. } => bounds(lines).grow(thick / 2.0 + 1.0),
            Draw::Glyph {
                face,
                at: [x, y],
                slide,
                clip,
                ..
            } => {
                let size = face.size;
                let all = Rect {
                    x: x - size * 0.25,
                    y: y + slide - size * 1.2,
                    w: size * 1.5,
                    h: size * 1.7,
                };
                let clip = Rect {
                    x: clip[0],
                    y: all.y,
                    w: clip[1] - clip[0],
                    h: all.h,
                };
                all.intersect(clip)
            }
            Draw::Group(group) => {
                let clips = group.masks.iter().filter_map(|mask| match mask {
                    Mask::Clip(round) => Some(round.rect),
                    Mask::Ramp { .. } => None,
                });
                let r = clips.fold(self.bounds(&group.kids), Rect::intersect);
                if group.angle == 0.0 {
                    r
                } else {
                    r.grow(r.w.max(r.h) * 0.3)
                }
            }
        };
        draws
            .iter()
            .map(one)
            .filter(|r| r.w > 0.0 && r.h > 0.0)
            .reduce(Rect::union)
            .unwrap_or_default()
    }

    fn one(&self, draw: &Draw, canvas: &mut Canvas) {
        let area_of = self.bounds(std::slice::from_ref(draw));
        match draw {
            Draw::Box(round, fill) => {
                canvas.blend(area_of, |x, y| fade(fill.at(x, y), round.cover(x, y)))
            }
            Draw::Shadow {
                of,
                sigma,
                color,
                hole,
            } => {
                let outside = |x, y| 1.0 - hole.cover(x, y);
                if *sigma == 0.0 {
                    return canvas
                        .blend(area_of, |x, y| fade(*color, of.cover(x, y) * outside(x, y)));
                }
                // 位置只差整数像素的投影是同一张
                let (dx, dy) = (of.rect.x.floor(), of.rect.y.floor());
                let mut home = *of;
                (home.rect.x, home.rect.y) = (of.rect.x - dx, of.rect.y - dy);
                let gray = self.shadow(&home, *sigma);
                canvas.blend(area_of, |x, y| {
                    fade(*color, gray.at(x - dx, y - dy) * outside(x, y))
                });
            }
            Draw::Drop {
                of,
                shift,
                sigma,
                color,
                whole,
            } => {
                // 只算画布附近的：模糊要往外多看 3 倍 sigma，还有挪开的那些
                let near = canvas.area().grow(sigma * 3.0 + 1.0).intersect(area_of);
                let far = shift[0].abs().max(shift[1].abs()) + 1.0;
                let mut shape = Canvas::new(self.bounds(of).intersect(near.grow(far)));
                self.all(of, &mut shape);
                let mut gray = Gray::fill(near, |x, y| shape.sample(x - shift[0], y - shift[1])[3]);
                gray.blur(*sigma);
                canvas.blend(area_of, |x, y| fade(*color, gray.at(x, y)));
                if *whole {
                    let own = |x: f32, y: f32| shape.at(x.floor() as i32, y.floor() as i32);
                    canvas.blend(shape.area(), own);
                }
            }
            Draw::Arc {
                center,
                radius,
                thick,
                span,
                round,
                color,
            } => {
                let cover = arc(*center, *radius, *thick, *span, *round);
                canvas.blend(area_of, |x, y| fade(*color, cover(x, y)));
            }
            Draw::Area { lines, fill } => {
                let gray = area(lines);
                canvas.blend(area_of, |x, y| fade(fill.at(x, y), gray.at(x, y)));
            }
            Draw::Stroke {
                lines,
                thick,
                round,
                color,
            } => {
                let gray = stroke(lines, *thick, *round, canvas.area());
                canvas.blend(area_of, |x, y| fade(*color, gray.at(x, y)));
            }
            Draw::Glyph {
                face,
                ch,
                at,
                slide,
                clip,
                color,
            } => {
                // 横向落在四分之一像素上，基线落在整像素上，和浏览器一样
                let x = (at[0] * 4.0).round() / 4.0;
                let glyph = self.fonts.glyph(face, *ch, ((x - x.floor()) * 4.0) as u8);
                let light = light(*color);
                let make = || Rc::new(tones(light, self.fonts.contrast()));
                let tone = self
                    .tones
                    .borrow_mut()
                    .entry(light)
                    .or_insert_with(make)
                    .clone();
                let a = glyph.a.iter().map(|&a| tone[usize::from(a)]).collect();
                let (gx, gy) = (x.floor() as i32 + glyph.x, at[1].round() as i32 + glyph.y);
                let gray = Gray {
                    x: gx,
                    y: gy,
                    w: glyph.w,
                    h: glyph.h,
                    a,
                };
                let part = slide - slide.floor();
                canvas.blend(area_of, |x, y| {
                    let y = y - slide.floor();
                    let a = if part == 0.0 {
                        gray.at(x, y)
                    } else {
                        gray.at(x, y) * (1.0 - part) + gray.at(x, y - 1.0) * part
                    };
                    fade(*color, if x > clip[0] && x < clip[1] { a } else { 0.0 })
                });
            }
            Draw::Group(group) => self.group(group, area_of, canvas),
        }
    }

    fn shadow(&self, of: &Round, sigma: f32) -> Rc<Gray> {
        let r = of.rect;
        let numbers = [r.x, r.y, r.w, r.h, sigma]
            .into_iter()
            .chain(of.radii.into_iter().flatten());
        let key: Vec<u32> = numbers.map(f32::to_bits).collect();
        let mut known = self.shadows.borrow_mut();
        if known.len() > 8 && !known.contains_key(&key) {
            known.clear();
        }
        let make = || {
            let mut gray = Gray::fill(r.grow(sigma * 3.0 + 1.0), |x, y| of.cover(x, y));
            gray.blur(sigma);
            Rc::new(gray)
        };
        known.entry(key).or_insert_with(make).clone()
    }

    fn group(&self, group: &Group, area: Rect, canvas: &mut Canvas) {
        let flat = if group.angle == 0.0 {
            area.intersect(canvas.area())
        } else {
            self.bounds(&group.kids)
        };
        let mut inside = Canvas::new(flat);
        self.all(&group.kids, &mut inside);
        let (x0, y0, w) = (
            inside.x as f32 + 0.5,
            inside.y as f32 + 0.5,
            inside.w.max(1),
        );
        for (i, px) in inside
            .px
            .iter_mut()
            .enumerate()
            .filter(|(_, px)| px[3] > 0.0)
        {
            let (x, y) = (x0 + (i % w) as f32, y0 + (i / w) as f32);
            let k = group
                .masks
                .iter()
                .map(|mask| mask.at(x, y))
                .product::<f32>()
                * group.opacity;
            *px = fade(
                if group.black {
                    [0.0, 0.0, 0.0, px[3]]
                } else {
                    *px
                },
                k,
            );
        }
        if group.angle == 0.0 {
            return canvas.blend(flat, |x, y| inside.at(x as i32, y as i32));
        }
        if group.angle.abs() >= 90.0 {
            return;
        }
        // 绕中间那条横轴翻，从 depth 远的地方看过来（没写就是很远）：反过来算每个像素看到的是原图的哪里
        let (sin, cos) = group.angle.to_radians().sin_cos();
        let depth = if group.depth > 0.0 { group.depth } else { 1e6 };
        let [cx, cy] = group.center;
        canvas.blend(area, |x, y| {
            let sy = y - cy;
            let v = sy * depth / (cos * depth + sy * sin);
            let u = (x - cx) * (depth - v * sin) / depth;
            inside.sample(cx + u, cy + v)
        });
    }
}

impl Canvas {
    /// 存成 BGRA，一个分量一个字节，颜色预乘过
    pub fn bytes(&self) -> Vec<u8> {
        let byte = |v: f32| (v * 255.0 + 0.5) as u8;
        self.px
            .iter()
            .flat_map(|&[r, g, b, a]| [byte(b), byte(g), byte(r), byte(a)])
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::super::draw::Affine;
    use super::*;

    fn total(gray: &Gray) -> f32 {
        gray.a.iter().sum()
    }

    #[test]
    fn polygon_covers_its_exact_area() {
        let line = Line {
            points: vec![[1.3, 2.1], [21.7, 5.2], [8.4, 17.9]],
            closed: true,
        };
        let want = ((21.7 - 1.3) * (17.9 - 2.1) - (8.4 - 1.3) * (5.2 - 2.1)) / 2.0;
        assert!((total(&area(&[line])) - want).abs() < 0.01);
        // 右下角正好在整像素上，那里还停着一段长度是 0 的
        let line = Line {
            points: vec![[5.0, 1.0], [5.0, 5.0], [5.0, 5.0], [1.0, 5.0]],
            closed: true,
        };
        assert_eq!(total(&area(&[line])), 8.0);
    }

    /// 小数加减差一点点时，也不会画到画布外面去
    #[test]
    fn edges_never_leave_the_canvas() {
        let all = |from: f32, size: f32| Rect {
            x: from,
            y: from,
            w: size,
            h: size,
        };
        for i in 0..200 {
            let mut canvas = Canvas::new(all(-60.0, 100.0));
            canvas.blend(all(-50.0 + i as f32 * 0.0137, 500.0), |_, _| [1.0; 4]);
            assert_eq!(canvas.px[canvas.px.len() - 1], [1.0; 4]);
        }
    }

    #[test]
    fn stroke_is_as_wide_as_asked() {
        let line = Line {
            points: vec![[5.0, 5.0], [25.0, 20.0]],
            closed: false,
        };
        let canvas = Rect {
            w: 40.0,
            h: 40.0,
            ..Rect::default()
        };
        let flat = total(&stroke(std::slice::from_ref(&line), 3.0, false, canvas));
        assert!((flat - 75.0).abs() < 1.0, "{flat}");
        let round = total(&stroke(&[line], 3.0, true, canvas));
        assert!((round - 75.0 - 7.07).abs() < 1.0, "{round}");
    }

    #[test]
    fn turned_box_keeps_its_size() {
        let round = Round {
            rect: Rect {
                x: 10.0,
                y: 10.0,
                w: 30.0,
                h: 12.0,
            },
            radii: [[4.0; 2]; 4],
        };
        let want = 30.0 * 12.0 - (4.0 - std::f32::consts::PI) * 16.0;
        let turned = total(&area(&round.outline(&Affine::around(
            [25.0, 16.0],
            33.0,
            [1.0, 1.0],
        ))));
        assert!((turned - want).abs() < 1.0, "{turned} {want}");
        // 翻过来的也一样
        let flipped = total(&area(&round.outline(&Affine::around(
            [25.0, 16.0],
            0.0,
            [-1.0, 1.0],
        ))));
        assert!((flipped - want).abs() < 1.0, "{flipped} {want}");
    }

    #[test]
    fn blur_keeps_the_weight() {
        let mut gray = Gray::fill(
            Rect {
                x: 0.0,
                y: 0.0,
                w: 40.0,
                h: 40.0,
            },
            |x, y| f32::from((x - 20.0).hypot(y - 20.0) < 5.0),
        );
        let before = total(&gray);
        gray.blur(3.0);
        assert!((total(&gray) - before).abs() < 0.01);
    }

    #[test]
    fn text_tone_depends_on_brightness() {
        // 同样盖住一半，白字比黑字浓；两头不动，中间一直往上走
        let half = |v: f32| tones(light([v, v, v, 1.0]), 1.0)[128];
        assert!(half(1.0) > 0.7 && half(0.0) < 0.5);
        let tone = tones(4, 1.0);
        assert!(tone[0].abs() < 1e-3 && (tone[255] - 1.0).abs() < 1e-3);
        assert!(tone.windows(2).all(|pair| pair[0] <= pair[1]));
        // 对着真实浏览器量出来的分档
        for (color, step) in [
            ([255, 159, 10], 4),
            ([255, 128, 41], 5),
            ([209, 87, 11], 3),
            ([10, 132, 255], 3),
            ([48, 209, 88], 5),
        ] {
            let [r, g, b] = color.map(|v: u8| f32::from(v) / 255.0);
            assert_eq!(light([r, g, b, 1.0]), step, "{color:?}");
        }
    }
}

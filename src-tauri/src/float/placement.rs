//! 悬浮窗放在哪里（纯计算）。坐标、尺寸都是物理像素，常量是逻辑像素，乘 `dpr` 换算。
//!
//! 窗口比悬浮窗本身大一圈（`PAD`），放投影、悬停放大和按钮展开；悬浮窗在窗口里按贴边方向对齐：
//! 贴右时右对齐，展开往左长、右边缘不动；没贴边时居中，展开两边各长一半。
//!
//! 横竖两个方向的规则完全一样，所以都拆成一维来算（`Span`）。

use serde::{Deserialize, Serialize};

/// 窗口四周的边距
pub const PAD: Pad = Pad {
    left: 18.0,
    right: 18.0,
    top: 16.0,
    bottom: 22.0,
};
/// 贴边时悬浮窗离屏幕可用区域边缘的距离；拖动时也不会比这更靠边
const EDGE_GAP: f64 = 12.0;
/// 松手时离边缘多近就贴过去
const SNAP: f64 = 32.0;
/// 悬停时整体放大的比例
pub const LIFT: f64 = 1.04;
/// 按住后动了这么远才算拖动，单纯点一下不会挪窗口
pub const DRAG_START: f64 = 4.0;

pub struct Pad {
    pub left: f64,
    pub right: f64,
    pub top: f64,
    pub bottom: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct Size {
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// 一块屏幕
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Screen {
    /// 可用区域（不含任务栏）
    pub area: Rect,
    /// 显示缩放，1 是 100%
    pub dpr: f64,
}

/// 一个方向上的起点和长度
#[derive(Clone, Copy)]
struct Span {
    at: f64,
    len: f64,
}

impl Rect {
    pub fn new(at: Point, size: Size) -> Self {
        Self {
            x: at.x,
            y: at.y,
            width: size.width,
            height: size.height,
        }
    }

    pub fn size(&self) -> Size {
        Size {
            width: self.width,
            height: self.height,
        }
    }

    pub fn center(&self) -> Point {
        Point {
            x: self.x + self.width / 2.0,
            y: self.y + self.height / 2.0,
        }
    }

    fn across(&self) -> Span {
        Span {
            at: self.x,
            len: self.width,
        }
    }

    fn down(&self) -> Span {
        Span {
            at: self.y,
            len: self.height,
        }
    }
}

/// 贴着哪一头。网页版以前存的是 left / right / top / bottom，也认
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Edge {
    /// 左边或上边
    #[serde(alias = "left", alias = "top")]
    Start,
    /// 右边或下边
    #[serde(alias = "right", alias = "bottom")]
    End,
}

/// 摆放：横竖各贴哪一头；没贴边的方向记悬浮窗中心
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Placement {
    pub ax: Option<Edge>,
    pub ay: Option<Edge>,
    pub cx: f64,
    pub cy: f64,
}

impl Default for Placement {
    /// 第一次打开时的位置：主屏右上角
    fn default() -> Self {
        Self {
            ax: Some(Edge::End),
            ay: Some(Edge::Start),
            cx: 0.0,
            cy: 0.0,
        }
    }
}

impl Placement {
    /// 记下的中心，用来找在哪块屏幕上。从没拖过时是 (0, 0)，正好在主屏
    pub fn center(&self) -> Point {
        Point {
            x: self.cx,
            y: self.cy,
        }
    }

    /// 按摆放和窗口大小算出窗口左上角；没贴边时让悬浮窗中心落在记下的中心，并留在屏幕里
    pub fn window_at(&self, window: Size, Screen { area, dpr }: Screen) -> Point {
        let (x_pad, y_pad) = ((PAD.left, PAD.right), (PAD.top, PAD.bottom));
        Point {
            x: window_start(self.ax, self.cx, window.width, area.across(), x_pad, dpr),
            y: window_start(self.ay, self.cy, window.height, area.down(), y_pad, dpr),
        }
    }

    /// 悬浮窗在窗口里的位置：贴哪边就靠哪边，没贴边时居中。都是物理像素
    pub fn shape_in(&self, window: Size, shape: Size, dpr: f64) -> Rect {
        let start = |edge, window: f64, shape: f64, before: f64, after: f64| match edge {
            Some(Edge::Start) => before * dpr,
            Some(Edge::End) => window - after * dpr - shape,
            None => (window + (before - after) * dpr - shape) / 2.0,
        };
        Rect {
            x: start(self.ax, window.width, shape.width, PAD.left, PAD.right),
            y: start(self.ay, window.height, shape.height, PAD.top, PAD.bottom),
            width: shape.width,
            height: shape.height,
        }
    }

    /// 拖完松手：悬浮窗（`shape` 是它在屏幕上的位置）离哪条边近就贴过去，没贴边的方向记下它的中心
    pub fn settle(shape: Rect, Screen { area, dpr }: Screen) -> Self {
        let Point { x: cx, y: cy } = shape.center();
        Self {
            ax: near_edge(shape.across(), area.across(), dpr),
            ay: near_edge(shape.down(), area.down(), dpr),
            cx,
            cy,
        }
    }

    /// 拖角缩放：鼠标从按下处挪了 `by`，悬浮窗该放大几倍（`shape` 是按下时悬浮窗的大小）。
    /// 拖角在贴边方向的对面，贴着的边不动；没贴边时从中心放大，拖角只走大小变化的一半。
    /// 按拖角离鼠标最近来算，斜着拖、只横着或只竖着拖都能放大缩小。
    pub fn resize_ratio(&self, by: Point, shape: Size) -> f64 {
        // 放大一倍时拖角在这个方向上挪多远
        let reach = |edge: Option<Edge>, len: f64| match edge {
            Some(Edge::Start) => len,
            Some(Edge::End) => -len,
            None => len / 2.0,
        };
        let (gx, gy) = (reach(self.ax, shape.width), reach(self.ay, shape.height));
        1.0 + (by.x * gx + by.y * gy) / (gx * gx + gy * gy)
    }
}

/// 四舍五入，正好一半时往大取（和网页的 `Math.round` 一致）
fn round(value: f64) -> f64 {
    (value + 0.5).floor()
}

fn window_start(
    edge: Option<Edge>,
    center: f64,
    window: f64,
    area: Span,
    (before, after): (f64, f64),
    dpr: f64,
) -> f64 {
    let end = area.at + area.len;
    round(match edge {
        Some(Edge::Start) => area.at + (EDGE_GAP - before) * dpr,
        Some(Edge::End) => end - window - (EDGE_GAP - after) * dpr,
        None => {
            // 两头边距不一样，悬浮窗的中心不在窗口正中
            let middle = (window + (before - after) * dpr) / 2.0;
            clamp(
                center - middle,
                area.at - before * dpr,
                end - window + after * dpr,
            )
        }
    })
}

fn near_edge(shape: Span, area: Span, dpr: f64) -> Option<Edge> {
    let near = SNAP * dpr;
    if shape.at - area.at < near {
        Some(Edge::Start)
    } else if area.at + area.len - (shape.at + shape.len) < near {
        Some(Edge::End)
    } else {
        None
    }
}

/// 屏幕比悬浮窗还小时以左、上为准
fn clamp(value: f64, min: f64, max: f64) -> f64 {
    value.min(max).max(min)
}

/// 窗口大小：悬浮窗展开时的大小（物理像素）+ 放大余量 + 边距
pub fn window_size(shape: Size, dpr: f64) -> Size {
    // 除掉算到最后一位的误差，免得正好整数时多出一像素
    let whole = |len: f64| (len - 1e-6).ceil();
    Size {
        width: whole(shape.width * LIFT + (PAD.left + PAD.right) * dpr),
        height: whole(shape.height * LIFT + (PAD.top + PAD.bottom) * dpr),
    }
}

/// 拖动时悬浮窗不出屏幕：挪进可用区域（离边缘至少 `EDGE_GAP`）后的左上角
fn keep_inside(shape: Rect, Screen { area, dpr }: Screen) -> Point {
    let gap = EDGE_GAP * dpr;
    let inside = |s: Span, a: Span| clamp(s.at, a.at + gap, a.at + a.len - s.len - gap);
    Point {
        x: inside(shape.across(), area.across()),
        y: inside(shape.down(), area.down()),
    }
}

/// 点所在的屏幕；落在屏幕之间的缝里、或者原来那块屏幕拔了，就取最近的
pub fn nearest(screens: &[Screen], at: Point) -> Option<Screen> {
    let away = |p: f64, s: Span| p - clamp(p, s.at, s.at + s.len - 1.0);
    let distance = |s: &Screen| away(at.x, s.area.across()).hypot(away(at.y, s.area.down()));
    screens
        .iter()
        .copied()
        .min_by(|a, b| distance(a).total_cmp(&distance(b)))
}

/// 按住拖动。自己挪窗口，不走系统的窗口拖动（那样会激活窗口、抢走下面软件的焦点）
#[derive(Debug, Clone, Copy)]
pub struct Drag {
    /// 按下时鼠标和窗口左上角的屏幕位置
    press: Point,
    window: Point,
    moved: bool,
}

impl Drag {
    pub fn new(press: Point, window: Point) -> Self {
        Self {
            press,
            window,
            moved: false,
        }
    }

    /// 真的拖动了；没有的话松手算点击
    pub fn moved(&self) -> bool {
        self.moved
    }

    /// 拖到显示缩放不同的屏幕上，窗口大小变成 `k` 倍：抓着的还是原来那一点
    pub fn rescale(&mut self, k: f64) {
        self.window.x = self.press.x + (self.window.x - self.press.x) * k;
        self.window.y = self.press.y + (self.window.y - self.press.y) * k;
    }

    /// 鼠标到了 `cursor`，窗口左上角该在哪；还没拖出 4px 时为空。
    /// `shape` 是悬浮窗在窗口里的位置，它不会出鼠标所在的那块屏幕
    pub fn window_at(
        &mut self,
        cursor: Point,
        shape: Rect,
        screens: &[Screen],
        dpr: f64,
    ) -> Option<Point> {
        let (dx, dy) = (cursor.x - self.press.x, cursor.y - self.press.y);
        self.moved |= dx.hypot(dy) >= DRAG_START * dpr;
        if !self.moved {
            return None;
        }
        let (mut x, mut y) = (self.window.x + dx, self.window.y + dy);
        if let Some(screen) = nearest(screens, cursor) {
            let on_screen = Rect {
                x: x + shape.x,
                y: y + shape.y,
                ..shape
            };
            let inside = keep_inside(on_screen, screen);
            x = inside.x - shape.x;
            y = inside.y - shape.y;
        }
        Some(Point {
            x: round(x),
            y: round(y),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Screen = Screen {
        area: rect(0.0, 0.0, 1920.0, 1040.0),
        dpr: 1.0,
    };
    const WINDOW: Size = Size {
        width: 129.0,
        height: 72.0,
    };

    const fn rect(x: f64, y: f64, width: f64, height: f64) -> Rect {
        Rect {
            x,
            y,
            width,
            height,
        }
    }

    const fn point(x: f64, y: f64) -> Point {
        Point { x, y }
    }

    fn placement(ax: Option<Edge>, ay: Option<Edge>, cx: f64, cy: f64) -> Placement {
        Placement { ax, ay, cx, cy }
    }

    #[test]
    fn window_leaves_room_for_growth_lift_and_shadow() {
        let shape = |k| Size {
            width: 89.0 * k,
            height: 32.0 * k,
        };
        // 89 × 1.04 + 36 = 128.56 → 129；32 × 1.04 + 38 = 71.28 → 72
        assert_eq!(window_size(shape(1.0), 1.0), WINDOW);
        let sharp = window_size(shape(1.5), 1.5);
        assert_eq!((sharp.width, sharp.height), (193.0, 107.0));
    }

    #[test]
    fn snapped_window_keeps_the_gap() {
        // 贴右上：悬浮窗离右边、上边各 12
        let at = Placement::default().window_at(WINDOW, SCREEN);
        assert_eq!(at.x + WINDOW.width - PAD.right, 1920.0 - 12.0);
        assert_eq!(at.y + PAD.top, 12.0);
        // 贴左下：按下边距算，不会被任务栏挡住
        let at = placement(Some(Edge::Start), Some(Edge::End), 0.0, 0.0).window_at(WINDOW, SCREEN);
        assert_eq!(at.x + PAD.left, 12.0);
        assert_eq!(at.y + WINDOW.height - PAD.bottom, 1040.0 - 12.0);
    }

    #[test]
    fn free_window_centers_the_shape_and_stays_on_screen() {
        let at = placement(None, None, 960.0, 500.0).window_at(WINDOW, SCREEN);
        assert_eq!(at.x, 896.0); // 960 - 64.5，正好一半往大取
        // 悬浮窗在窗口里上边距 16、下边距 22，中心 = 窗口顶 + 16 + (72 - 38) / 2
        assert_eq!(
            at.y + PAD.top + (WINDOW.height - PAD.top - PAD.bottom) / 2.0,
            500.0
        );
        let out = placement(None, None, 5000.0, -300.0).window_at(WINDOW, SCREEN);
        assert_eq!(out.x + WINDOW.width - PAD.right, 1920.0);
        assert_eq!(out.y + PAD.top, 0.0);
    }

    #[test]
    fn settle_snaps_when_close_and_remembers_center() {
        let near_right = Placement::settle(rect(1810.0, 400.0, 90.0, 30.0), SCREEN);
        assert_eq!(near_right, placement(Some(Edge::End), None, 1855.0, 415.0));
        let middle = Placement::settle(rect(800.0, 400.0, 90.0, 30.0), SCREEN);
        assert_eq!(middle, placement(None, None, 845.0, 415.0));
        // 吸附距离跟着显示器缩放
        let sharp = Screen { dpr: 2.0, ..SCREEN };
        let top = |y| Placement::settle(rect(800.0, y, 180.0, 60.0), sharp).ay;
        assert_eq!(top(50.0), Some(Edge::Start));
        assert_eq!(top(70.0), None);
    }

    #[test]
    fn nearest_screen_wins() {
        let second = Screen {
            area: rect(1920.0, 0.0, 2560.0, 1400.0),
            dpr: 1.5,
        };
        let screens = [SCREEN, second];
        assert_eq!(nearest(&screens, point(2000.0, 500.0)), Some(second));
        assert_eq!(nearest(&screens, point(100.0, 1300.0)), Some(SCREEN));
        assert_eq!(nearest(&[], Point::default()), None);
    }

    #[test]
    fn grip_scales_from_the_snapped_corner() {
        let shape = Size {
            width: 100.0,
            height: 40.0,
        };
        let close = |a: f64, b: f64| assert!((a - b).abs() < 1e-9, "{a} != {b}");
        // 贴右上时拖角在左下，往左下拖放大，往右上拖缩小
        let corner = Placement::default();
        close(corner.resize_ratio(point(-100.0, 40.0), shape), 2.0);
        close(corner.resize_ratio(point(50.0, -20.0), shape), 0.5);
        // 只横着拖：按拖角离鼠标最近算
        close(
            corner.resize_ratio(point(-100.0, 0.0), shape),
            1.0 + 10000.0 / 11600.0,
        );
        // 没贴边时从中心放大，拖角只走一半，同样的位移放大两倍
        let free = placement(None, None, 0.0, 0.0);
        close(free.resize_ratio(point(50.0, 20.0), shape), 2.0);
    }

    #[test]
    fn drag_needs_four_pixels_then_follows_the_cursor() {
        let shape = rect(18.0, 16.0, 90.0, 30.0);
        let mut drag = Drag::new(point(500.0, 300.0), point(450.0, 280.0));
        assert_eq!(
            drag.window_at(point(503.0, 300.0), shape, &[SCREEN], 1.0),
            None
        );
        assert!(!drag.moved());
        let to = drag.window_at(point(510.0, 305.0), shape, &[SCREEN], 1.0);
        assert_eq!(to, Some(point(460.0, 285.0)));
        // 已经算拖动了，再回到原处也跟着
        let back = drag.window_at(point(500.0, 300.0), shape, &[SCREEN], 1.0);
        assert_eq!(back, Some(point(450.0, 280.0)));
        assert!(drag.moved());
        // 拖出屏幕时悬浮窗停在离边缘 12 的地方
        let out = drag.window_at(point(-900.0, 5000.0), shape, &[SCREEN], 1.0);
        assert_eq!(out, Some(point(12.0 - 18.0, 1040.0 - 30.0 - 12.0 - 16.0)));
    }

    #[test]
    fn placement_saved_by_the_web_page_is_readable() {
        let old = r#"{"ax":"right","ay":null,"cx":1855.5,"cy":415}"#;
        let read: Placement = serde_json::from_str(old).unwrap();
        assert_eq!(read, placement(Some(Edge::End), None, 1855.5, 415.0));
        let top: Placement =
            serde_json::from_str(r#"{"ax":"left","ay":"top","cx":0,"cy":0}"#).unwrap();
        assert_eq!((top.ax, top.ay), (Some(Edge::Start), Some(Edge::Start)));
        let saved = serde_json::to_string(&read).unwrap();
        assert_eq!(serde_json::from_str::<Placement>(&saved).unwrap(), read);
    }
}

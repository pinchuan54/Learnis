//! 悬浮窗的窗口现在该在哪、多大：按画面量出来的大小摆好，按住拖动，拖角缩放（算法在 `placement`）。
//!
//! 这里不碰系统：鼠标在哪、有哪几块屏幕由外面告诉它，算出来的位置由画面去摆。
//! 画面只报告「按在哪个部件上、松在哪个部件上」，算点击还是算拖动也在这里定。

use serde::{Deserialize, Serialize};

use super::placement::{self, Drag, Edge, Placement, Point, Rect, Screen, Size};
use crate::domain::settings::FLOAT_SCALE_RANGE;

/// 大小按 5% 一档
const SCALE_STEP: f64 = 5.0;

/// 画面量出来的悬浮窗大小（逻辑像素）
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub struct Shape {
    /// 收起时的宽和高
    pub width: f64,
    pub height: f64,
    /// 悬停展开时多出的宽度
    pub growth: f64,
    /// 量的时候是多大（百分比）：调大小时先按比例算，不等画面重新量
    pub scale: i64,
}

/// 悬浮窗上能按的部件
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Part {
    /// 开始 / 暂停按钮
    Toggle,
    /// 拖角
    Grip,
    Body,
}

/// 正按着做什么
#[derive(Debug, Clone, Copy)]
enum Hold {
    /// 按住拖动，没拖出去就松手算点了 `part`；锁定位置时没有 `drag`
    Move { part: Part, drag: Option<Drag> },
    /// 拖角缩放：按下时鼠标在哪、悬浮窗多大（物理像素、百分比），现在拖到了多大
    Resize {
        press: Point,
        shape: Size,
        from: i64,
        to: i64,
    },
}

/// 松手以后要做的事
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Done {
    /// 点了开始 / 暂停
    Click,
    /// 换了地方，要记下来
    Moved(Placement),
    /// 换了大小，要保存
    Scaled(i64),
}

/// 画面要知道的：靠哪边对齐，是不是正拖着
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize)]
pub struct Pose {
    pub ax: Option<Edge>,
    pub ay: Option<Edge>,
    pub held: Option<Held>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Held {
    Move,
    Resize,
}

#[derive(Debug, Default)]
pub struct Stage {
    placement: Placement,
    shape: Option<Shape>,
    hold: Option<Hold>,
    screens: Vec<Screen>,
    /// 窗口所在屏幕的显示缩放
    dpr: f64,
    /// 设置里的大小（百分比）和锁定位置
    saved_scale: i64,
    locked: bool,
    /// 窗口该在的地方，和上次交出去摆的
    window: Rect,
    put: Option<Rect>,
}

impl Stage {
    pub fn pose(&self) -> Pose {
        let held = match self.hold {
            Some(Hold::Resize { .. }) => Some(Held::Resize),
            Some(Hold::Move { drag, .. }) if drag.is_some_and(|drag| drag.moved()) => {
                Some(Held::Move)
            }
            _ => None,
        };
        let Placement { ax, ay, .. } = self.placement;
        Pose { ax, ay, held }
    }

    /// 现在多大（百分比）：拖角时是拖到的大小，平时是设置里的
    pub fn scale(&self) -> i64 {
        match self.hold {
            Some(Hold::Resize { to, .. }) => to,
            _ => self.saved_scale,
        }
    }

    /// 窗口要摆到哪；和上次交出去的一样时为空
    pub fn take_window(&mut self) -> Option<Rect> {
        self.shape?;
        (self.put.replace(self.window) != Some(self.window)).then_some(self.window)
    }

    /// 现在有哪几块屏幕
    pub fn see(&mut self, screens: Vec<Screen>) {
        self.screens = screens;
        self.layout();
    }

    /// 跟上设置
    pub fn follow(&mut self, scale: i64, locked: bool) {
        (self.saved_scale, self.locked) = (scale, locked);
        self.layout();
    }

    /// 画面量了自己多大
    pub fn fit(&mut self, shape: Shape) {
        self.shape = Some(shape);
        self.layout();
    }

    pub fn place(&mut self, placement: Placement) {
        self.placement = placement;
        self.layout();
    }

    /// 窗口到了显示缩放不同的屏幕上，或者改了显示缩放：系统会动窗口的大小，要重新摆
    pub fn rescale(&mut self, dpr: f64) {
        if let Some(Hold::Move {
            drag: Some(drag), ..
        }) = &mut self.hold
        {
            drag.rescale(dpr / self.dpr);
        }
        (self.dpr, self.put) = (dpr, None);
        self.layout();
    }

    /// 画面关了，或者重新打开
    pub fn reset(&mut self) {
        (self.shape, self.hold, self.put) = (None, None, None);
    }

    /// 按下了。`window` 是窗口左上角实际在哪（换显示器时系统可能挪过它）
    pub fn press(&mut self, part: Part, cursor: Point, window: Point) {
        let from = self.saved_scale;
        self.hold = Some(match part {
            Part::Grip => Hold::Resize {
                press: cursor,
                shape: self.shape_size(),
                from,
                to: from,
            },
            _ => Hold::Move {
                part,
                drag: (!self.locked).then(|| Drag::new(cursor, window)),
            },
        });
    }

    /// 按着的时候鼠标到了 `cursor`
    pub fn drag(&mut self, cursor: Point) {
        let shape = self.shape_in_window();
        match &mut self.hold {
            Some(Hold::Move {
                drag: Some(drag), ..
            }) => {
                if let Some(at) = drag.window_at(cursor, shape, &self.screens, self.dpr) {
                    (self.window.x, self.window.y) = (at.x, at.y);
                }
            }
            Some(Hold::Resize {
                press,
                shape,
                from,
                to,
            }) => {
                let by = Point {
                    x: cursor.x - press.x,
                    y: cursor.y - press.y,
                };
                *to = snap_scale(*from as f64 * self.placement.resize_ratio(by, *shape));
                self.layout();
            }
            _ => {}
        }
    }

    /// 在 `part` 上松手了
    pub fn release(&mut self, part: Part) -> Option<Done> {
        let done = match self.hold.take()? {
            Hold::Move {
                drag: Some(drag), ..
            } if drag.moved() => {
                let shape = self.shape_in_window();
                let on_screen = Rect {
                    x: self.window.x + shape.x,
                    y: self.window.y + shape.y,
                    ..shape
                };
                let screen = placement::nearest(&self.screens, on_screen.center())?;
                self.placement = Placement::settle(on_screen, screen);
                Some(Done::Moved(self.placement))
            }
            Hold::Move { part: pressed, .. } => {
                (pressed == Part::Toggle && part == Part::Toggle).then_some(Done::Click)
            }
            Hold::Resize { from, to, .. } => {
                self.saved_scale = to;
                (from != to).then_some(Done::Scaled(to))
            }
        };
        self.layout();
        done
    }

    fn layout(&mut self) {
        let dragging = self.pose().held == Some(Held::Move);
        // 拖着的时候位置跟着鼠标，松手再说
        let screen = match placement::nearest(&self.screens, self.placement.center()) {
            Some(screen) if !dragging => screen,
            _ => return self.resize_dragged(),
        };
        self.dpr = screen.dpr;
        let size = self.window_size();
        self.window = Rect::new(self.placement.window_at(size, screen), size);
    }

    fn resize_dragged(&mut self) {
        let Size { width, height } = self.window_size();
        (self.window.width, self.window.height) = (width, height);
    }

    fn window_size(&self) -> Size {
        placement::window_size(self.shape_size(), self.dpr)
    }

    /// 悬浮窗展开着多大，物理像素
    fn shape_size(&self) -> Size {
        self.shape.map_or(Size::default(), |shape| {
            let k = self.scale() as f64 / shape.scale as f64 * self.dpr;
            Size {
                width: (shape.width + shape.growth) * k,
                height: shape.height * k,
            }
        })
    }

    fn shape_in_window(&self) -> Rect {
        self.placement
            .shape_in(self.window.size(), self.shape_size(), self.dpr)
    }
}

/// 取整到一档，不出范围
pub fn snap_scale(scale: f64) -> i64 {
    let (min, max) = FLOAT_SCALE_RANGE.into_inner();
    ((scale / SCALE_STEP).round() * SCALE_STEP).clamp(min as f64, max as f64) as i64
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Screen = Screen {
        area: Rect {
            x: 0.0,
            y: 0.0,
            width: 1920.0,
            height: 1040.0,
        },
        dpr: 1.0,
    };
    const SHAPE: Shape = Shape {
        width: 82.0,
        height: 32.0,
        growth: 7.0,
        scale: 100,
    };

    fn point(x: f64, y: f64) -> Point {
        Point { x, y }
    }

    /// 已经摆在主屏右上角的
    fn stage() -> Stage {
        let mut stage = Stage::default();
        stage.see(vec![SCREEN]);
        stage.follow(100, false);
        assert_eq!(stage.take_window(), None, "没量过大小，摆不了");
        stage.fit(SHAPE);
        stage
    }

    #[test]
    fn fits_the_window_once_measured() {
        let mut stage = stage();
        let window = stage.take_window().unwrap();
        assert_eq!((window.width, window.height), (129.0, 72.0));
        assert_eq!((window.x, window.y), (1920.0 - 129.0 + 6.0, -4.0));
        assert_eq!(stage.take_window(), None, "没变就不动窗口");
        // 改大小：先按比例算，不等画面重新量
        stage.follow(200, false);
        let bigger = stage.take_window().unwrap();
        assert_eq!((bigger.width, bigger.height), (222.0, 105.0));
        assert_eq!(
            bigger.x + bigger.width,
            window.x + window.width,
            "右边缘不动"
        );
    }

    #[test]
    fn a_still_press_is_a_click_on_the_button_only() {
        let mut stage = stage();
        let mut click = |from, to| {
            stage.press(from, point(1850.0, 30.0), point(1797.0, -4.0));
            stage.drag(point(1852.0, 31.0));
            assert_eq!(stage.pose().held, None);
            stage.release(to)
        };
        assert_eq!(click(Part::Toggle, Part::Toggle), Some(Done::Click));
        assert_eq!(click(Part::Toggle, Part::Body), None);
        assert_eq!(click(Part::Body, Part::Body), None);
    }

    #[test]
    fn dragging_moves_then_settles() {
        let mut stage = stage();
        let start = stage.take_window().unwrap();
        // 从按钮上按下也能拖，拖动了就不算点击
        stage.press(Part::Toggle, point(1850.0, 30.0), point(start.x, start.y));
        stage.drag(point(950.0, 430.0));
        assert_eq!(stage.pose().held, Some(Held::Move));
        let moved = stage.take_window().unwrap();
        assert_eq!(point(moved.x, moved.y), point(start.x - 900.0, 396.0));
        // 拖着的时候内容变宽，位置照样跟着鼠标
        stage.fit(Shape {
            width: 100.0,
            ..SHAPE
        });
        let wider = stage.take_window().unwrap();
        assert_eq!((wider.x, wider.y), (moved.x, moved.y));
        assert!(wider.width > moved.width);

        let Some(Done::Moved(placement)) = stage.release(Part::Toggle) else {
            panic!("松手要记下新位置");
        };
        assert_eq!((placement.ax, placement.ay), (None, None));
        assert_eq!(stage.pose(), Pose::default());
    }

    #[test]
    fn dropping_near_an_edge_snaps_to_it() {
        let mut stage = stage();
        let start = stage.take_window().unwrap();
        stage.press(Part::Body, point(1850.0, 30.0), point(start.x, start.y));
        stage.drag(point(50.0, 1035.0));
        assert!(matches!(stage.release(Part::Body), Some(Done::Moved(_))));
        let Pose { ax, ay, .. } = stage.pose();
        assert_eq!((ax, ay), (Some(Edge::Start), Some(Edge::End)));
        let window = stage.take_window().unwrap();
        assert_eq!(window.x + 18.0, 12.0);
        assert_eq!(window.y + window.height - 22.0, 1040.0 - 12.0);
    }

    #[test]
    fn locked_stays_put_but_the_button_still_works() {
        let mut stage = stage();
        stage.take_window();
        stage.follow(100, true);
        stage.press(Part::Toggle, point(1850.0, 30.0), point(1797.0, -4.0));
        stage.drag(point(900.0, 500.0));
        assert_eq!((stage.pose().held, stage.take_window()), (None, None));
        assert_eq!(stage.release(Part::Toggle), Some(Done::Click));
    }

    #[test]
    fn grip_resizes_in_steps_and_saves_on_release() {
        let mut stage = stage();
        let start = stage.take_window().unwrap();
        stage.press(Part::Grip, point(1820.0, 44.0), point(start.x, start.y));
        assert_eq!(stage.pose().held, Some(Held::Resize));
        // 贴右上时往左下拖是放大
        stage.drag(point(1820.0 - 45.0, 44.0 + 16.0));
        assert_eq!(stage.scale(), 150);
        let bigger = stage.take_window().unwrap();
        assert_eq!(bigger.x + bigger.width, start.x + start.width);
        stage.drag(point(0.0, 1040.0));
        assert_eq!(stage.scale(), 200, "不超过最大");
        assert_eq!(stage.release(Part::Body), Some(Done::Scaled(200)));
        assert_eq!(stage.scale(), 200, "设置还没读回来之前也不跳回去");
        // 按一下没动：不用保存
        stage.press(Part::Grip, point(0.0, 0.0), point(0.0, 0.0));
        assert_eq!(stage.release(Part::Grip), None);
    }

    #[test]
    fn dragging_onto_a_sharper_screen_keeps_the_grabbed_point() {
        let mut stage = stage();
        let sharp = Screen {
            area: Rect {
                x: 1920.0,
                width: 3840.0,
                height: 2100.0,
                ..SCREEN.area
            },
            dpr: 2.0,
        };
        stage.see(vec![SCREEN, sharp]);
        let start = stage.take_window().unwrap();
        // 抓着窗口里 (53, 34) 的地方
        let grab = point(start.x + 53.0, start.y + 34.0);
        stage.press(Part::Body, grab, point(start.x, start.y));
        stage.drag(point(3000.0, 600.0));
        stage.take_window();
        // 系统告诉我们显示缩放变成了 200%
        stage.rescale(2.0);
        stage.drag(point(3000.0, 600.0));
        let window = stage.take_window().unwrap();
        assert_eq!((window.width, window.height), (258.0, 143.0));
        assert_eq!((window.x, window.y), (3000.0 - 106.0, 600.0 - 68.0));
        // 松手后改成居中对齐，窗口会挪一点，悬浮窗在屏幕上不能跳
        let left = |stage: &Stage| stage.window.x + stage.shape_in_window().x;
        let before = left(&stage);
        stage.release(Part::Body);
        assert!((left(&stage) - before).abs() <= 1.0);
    }
}

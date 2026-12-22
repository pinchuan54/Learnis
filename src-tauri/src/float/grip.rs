//! 拖角：贴着悬浮窗圆角的外沿画一小段弧（同心、隔 2px），两头渐隐，拖它缩放。
//! 在贴边方向的对角，没贴边时在右下。

use super::placement::Edge;
use super::stage::Pose;
use crate::platform::Cursor;
use crate::skin::draw::{Draw, Group, Mask, Piece, Round};
use crate::skin::look::Rgba;

/// 弧的粗细、离形状多远（逻辑像素）
const THICK: f32 = 2.0;
const GAP: f32 = 2.0;
/// 能按的是弧和它里面那道缝，角度上只有看得见的一段（度）
const REACH: f32 = GAP + THICK;
const SPAN: (f32, f32) = (20.0, 70.0);

/// 浅色、深色
const COLOR: [Rgba; 2] = [
    [134.0 / 255.0, 134.0 / 255.0, 139.0 / 255.0, 1.0],
    [142.0 / 255.0, 142.0 / 255.0, 147.0 / 255.0, 1.0],
];

#[derive(Debug, Clone, Copy, Default)]
pub struct Grip {
    /// 那个圆角的圆心和半径
    center: [f32; 2],
    radius: f32,
    /// 从圆心往哪边，1 是右、下
    side: [f32; 2],
    /// 一个逻辑像素现在多大
    k: f32,
}

impl Grip {
    /// `body` 是悬浮窗的形状，`radius` 是它的圆角原来多大（逻辑像素）
    pub fn new(body: &Round, radius: f32, pose: Pose) -> Self {
        let sign = |edge| if edge == Some(Edge::End) { -1.0 } else { 1.0 };
        let (rect, r, side) = (body.rect, body.radii[0][0], [sign(pose.ax), sign(pose.ay)]);
        Self {
            center: [
                if side[0] > 0.0 {
                    rect.right() - r
                } else {
                    rect.x + r
                },
                if side[1] > 0.0 {
                    rect.bottom() - r
                } else {
                    rect.y + r
                },
            ],
            radius: r,
            side,
            k: r / radius.max(1.0),
        }
    }

    pub fn cursor(&self) -> Cursor {
        if self.side[0] == self.side[1] {
            Cursor::Falling
        } else {
            Cursor::Rising
        }
    }

    /// `clear` 是多清楚
    pub fn draw(&self, dark: bool, clear: f32) -> Piece {
        let ([cx, cy], [x, y], k) = (self.center, self.side, self.k);
        // 从 12 点起顺时针数，右上、右下、左下、左上各占四分之一圈
        let from = match (x > 0.0, y > 0.0) {
            (true, false) => 0.0,
            (true, true) => 0.25,
            (false, true) => 0.5,
            (false, false) => 0.75,
        };
        // 沿着弧从一头到另一头，中间五分之一最清楚
        let (outer, along) = (self.radius + REACH * k, [x, -y]);
        let zero = cx * along[0] + cy * along[1] - outer;
        let ramp = |from: f32, to: f32| Mask::Ramp {
            along,
            from: zero + from * 2.0 * outer,
            to: zero + to * 2.0 * outer,
        };
        Piece::Picture(vec![Draw::Group(Group {
            masks: vec![ramp(0.2, 0.4), ramp(0.8, 0.6)],
            opacity: clear,
            kids: vec![Draw::Arc {
                center: [cx, cy],
                radius: self.radius + (GAP + THICK / 2.0) * k,
                thick: THICK * k,
                span: [from, from + 0.25],
                round: false,
                color: COLOR[usize::from(dark)],
            }],
            ..Group::default()
        })])
    }

    /// 能按的那一段，一个多边形
    pub fn outline(&self) -> Vec<[f32; 2]> {
        let ([cx, cy], [x, y]) = (self.center, self.side);
        let (from, to) = SPAN;
        let at = |r: f32, step: i32| {
            let angle = (from + (to - from) * step as f32 / 10.0).to_radians();
            [cx + x * r * angle.cos(), cy + y * r * angle.sin()]
        };
        let outer = (0..=10).map(|step| at(self.radius + REACH * self.k, step));
        let inner = (0..=10).rev().map(|step| at(self.radius, step));
        outer.chain(inner).collect()
    }

    /// 点在不在能按的那一段里
    pub fn has(&self, [x, y]: [f32; 2]) -> bool {
        let to = [
            (x - self.center[0]) * self.side[0],
            (y - self.center[1]) * self.side[1],
        ];
        let far = to[0].hypot(to[1]);
        let angle = to[1].atan2(to[0]).to_degrees();
        (self.radius..=self.radius + REACH * self.k).contains(&far)
            && (SPAN.0..=SPAN.1).contains(&angle)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::skin::node::Rect;

    fn pose(ax: Option<Edge>, ay: Option<Edge>) -> Pose {
        Pose { ax, ay, held: None }
    }

    /// 100 × 32 的胶囊，放大到 2 倍
    fn grip(pose: Pose) -> Grip {
        let body = Round {
            rect: Rect {
                x: 10.0,
                y: 20.0,
                w: 200.0,
                h: 64.0,
            },
            radii: [[32.0; 2]; 4],
        };
        Grip::new(&body, 16.0, pose)
    }

    #[test]
    fn sits_opposite_to_the_snapped_corner() {
        let free = grip(pose(None, None));
        assert_eq!((free.center, free.side), ([178.0, 52.0], [1.0, 1.0]));
        assert_eq!(free.cursor(), Cursor::Falling);
        let top_right = grip(pose(Some(Edge::End), Some(Edge::Start)));
        assert_eq!(
            (top_right.center, top_right.side),
            ([42.0, 52.0], [-1.0, 1.0])
        );
        assert_eq!(top_right.cursor(), Cursor::Rising);
    }

    #[test]
    fn only_the_visible_arc_can_be_pressed() {
        let grip = grip(pose(None, None));
        let at = |far: f32, degrees: f32| {
            let angle = degrees.to_radians();
            [178.0 + far * angle.cos(), 52.0 + far * angle.sin()]
        };
        assert!(grip.has(at(36.0, 45.0)) && grip.has(at(39.0, 22.0)));
        // 悬浮窗里面、太远、弧的两头以外
        for outside in [
            at(31.0, 45.0),
            at(41.0, 45.0),
            at(36.0, 10.0),
            at(36.0, 80.0),
            at(36.0, 225.0),
        ] {
            assert!(!grip.has(outside), "{outside:?}");
        }
        assert!(grip.outline().iter().all(|[x, y]| {
            let far = (x - 178.0).hypot(y - 52.0);
            (31.9..=40.1).contains(&far)
        }));
    }
}

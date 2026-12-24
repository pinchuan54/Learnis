//! 鼠标停稳了没有（纯计算）。在悬浮窗上停稳，多半是要双击打开主窗口，`native` 拿它来提前建（#131）。
//!
//! 不能只看进来多久：慢慢路过、去点按钮的路上也会超过，建一次要约 2 秒处理器时间，白建不起。

use super::placement::{DRAG_START, Point};

/// 停这么久（秒）才算停稳
const STILL: f64 = 0.12;

/// 位置都是屏幕上的。按窗口里的位置算不行：松手后悬浮窗自己贴边，会当成鼠标动了
#[derive(Debug, Default)]
pub struct Rest {
    /// 从哪里算起
    from: Option<Point>,
    /// 到这个时刻就算停稳
    due: Option<f64>,
}

impl Rest {
    /// 鼠标到了 `at`。手会抖，动得够远才重新算
    pub fn moved(&mut self, at: Point, dpr: f64, now: f64) {
        let near = |from: Point| (at.x - from.x).hypot(at.y - from.y) < DRAG_START * dpr;
        if !self.from.is_some_and(near) {
            (self.from, self.due) = (Some(at), Some(now + STILL));
        }
    }

    /// 在 `at` 按下或松手了。挪开以前都不算停稳，不然刚拖完手还搭着，又白建一次
    pub fn pressed(&mut self, at: Option<Point>) {
        (self.from, self.due) = (at, None);
    }

    /// 停稳了；停一次只说一次
    pub fn settled(&mut self, now: f64) -> bool {
        self.due.take_if(|due| *due <= now).is_some()
    }

    /// 什么时候再来问
    pub fn due(&self) -> Option<f64> {
        self.due
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn at(x: f64) -> Point {
        Point { x, y: 500.0 }
    }

    #[test]
    fn settles_once_each_time_the_mouse_stops() {
        let mut rest = Rest::default();
        rest.moved(at(100.0), 1.0, 0.0);
        rest.moved(at(102.0), 1.0, 0.08);
        assert!(!rest.settled(0.11));
        assert!(rest.settled(0.12));
        assert!(!rest.settled(5.0));

        rest.moved(at(110.0), 1.0, 6.0);
        assert!(!rest.settled(6.1));
        assert!(rest.settled(6.13));
    }

    #[test]
    fn passing_by_slowly_never_settles() {
        // 每秒 100 逻辑像素，每 10 毫秒报一次，在上面待满 1 秒
        for dpr in [1.0, 1.75] {
            let mut rest = Rest::default();
            for i in 0..100 {
                let now = f64::from(i) * 0.01;
                rest.moved(at(now * 100.0 * dpr), dpr, now);
                assert!(!rest.settled(now));
            }
        }
    }

    #[test]
    fn a_press_calls_it_off_until_the_mouse_moves_away() {
        let mut rest = Rest::default();
        rest.moved(at(100.0), 1.0, 0.0);
        rest.pressed(Some(at(100.0)));
        assert!(!rest.settled(1.0));

        rest.pressed(Some(at(900.0)));
        rest.moved(at(901.0), 1.0, 2.0);
        assert!(!rest.settled(3.0));
        rest.moved(at(920.0), 1.0, 4.0);
        assert!(rest.settled(4.2));
    }
}

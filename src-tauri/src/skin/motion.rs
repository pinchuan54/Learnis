//! 会动的数：快慢曲线、过渡、循环动画走的钟。时间都是秒，从哪算起由外面定。

use serde::Deserialize;

/// 快慢曲线：贝塞尔曲线的两个控制点
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(from = "CurveIn")]
pub struct Curve(pub [f32; 4]);

#[derive(Deserialize)]
#[serde(untagged)]
enum CurveIn {
    Name(CurveName),
    Points([f32; 4]),
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum CurveName {
    Linear,
    Ease,
    InOut,
}

impl From<CurveIn> for Curve {
    fn from(curve: CurveIn) -> Self {
        match curve {
            CurveIn::Name(CurveName::Linear) => Self::LINEAR,
            CurveIn::Name(CurveName::Ease) => Self([0.25, 0.1, 0.25, 1.0]),
            CurveIn::Name(CurveName::InOut) => Self([0.42, 0.0, 0.58, 1.0]),
            CurveIn::Points(points) => Self(points),
        }
    }
}

impl Default for Curve {
    fn default() -> Self {
        Self::LINEAR
    }
}

impl Curve {
    pub const LINEAR: Self = Self([0.0, 0.0, 1.0, 1.0]);

    /// 时间走到 `t`（0 ~ 1）时，值走到几成
    pub fn at(self, t: f32) -> f32 {
        let [x1, y1, x2, y2] = self.0;
        if self == Self::LINEAR || t <= 0.0 || t >= 1.0 {
            return t.clamp(0.0, 1.0);
        }
        let bezier = |a: f32, b: f32, u: f32| {
            let v = 1.0 - u;
            3.0 * v * v * u * a + 3.0 * v * u * u * b + u * u * u
        };
        // 横坐标一直变大，对半找
        let (mut low, mut high) = (0.0, 1.0);
        for _ in 0..22 {
            let mid = (low + high) / 2.0;
            if bezier(x1, x2, mid) < t {
                low = mid
            } else {
                high = mid
            }
        }
        bezier(y1, y2, low)
    }
}

/// 过渡用多久、哪种快慢、等多久才开始
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(from = "TimingIn")]
pub struct Timing {
    pub seconds: f64,
    pub curve: Curve,
    pub delay: f64,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum TimingIn {
    Late(f64, Curve, f64),
    Plain(f64, Curve),
}

impl From<TimingIn> for Timing {
    fn from(timing: TimingIn) -> Self {
        let (seconds, curve, delay) = match timing {
            TimingIn::Late(seconds, curve, delay) => (seconds, curve, delay),
            TimingIn::Plain(seconds, curve) => (seconds, curve, 0.0),
        };
        Self {
            seconds,
            curve,
            delay,
        }
    }
}

/// 一项的过渡。值是一串数：颜色是四个分量，圆角是四个角……
#[derive(Debug, Clone)]
pub struct Track {
    from: Vec<f32>,
    to: Vec<f32>,
    /// 从哪个值开始算原路返回
    home: Vec<f32>,
    start: f64,
    timing: Timing,
    /// 原路返回时只走了几成，就只用几成的时间
    part: f64,
}

impl Track {
    pub fn still(value: Vec<f32>) -> Self {
        Self {
            from: value.clone(),
            home: value.clone(),
            to: value,
            start: f64::NEG_INFINITY,
            timing: Timing {
                seconds: 0.0,
                curve: Curve::LINEAR,
                delay: 0.0,
            },
            part: 1.0,
        }
    }

    pub fn live(&self, now: f64) -> bool {
        self.from != self.to
            && now < self.start + self.timing.delay + self.timing.seconds * self.part
    }

    /// 现在的值能用到什么时候：在走就是现在，还没开始就到开始，停着就一直能用
    pub fn until(&self, now: f64) -> f64 {
        if self.live(now) {
            now.max(self.start + self.timing.delay)
        } else {
            f64::INFINITY
        }
    }

    fn eased(&self, now: f64) -> f32 {
        let passed = now - self.start - self.timing.delay;
        self.timing
            .curve
            .at((passed / (self.timing.seconds * self.part)) as f32)
    }

    pub fn at(&self, now: f64) -> Vec<f32> {
        if !self.live(now) {
            return self.to.clone();
        }
        let k = self.eased(now);
        self.from
            .iter()
            .zip(&self.to)
            .map(|(a, b)| a + (b - a) * k)
            .collect()
    }

    /// 从现在的位置走到 `to`。中途改主意也不跳，规则和浏览器的过渡一样
    pub fn go(&mut self, to: Vec<f32>, timing: Timing, now: f64) {
        if to == self.to {
            return;
        }
        if to.len() != self.to.len() || timing.seconds == 0.0 {
            *self = Self::still(to);
            return;
        }
        let back = self.live(now) && to == self.home;
        let part = if back {
            f64::from(self.eased(now)) * self.part + 1.0 - self.part
        } else {
            1.0
        };
        *self = Self {
            from: self.at(now),
            home: std::mem::take(&mut self.to),
            to,
            start: now,
            timing,
            part: part.clamp(0.0, 1.0),
        };
    }
}

/// 暂停像唱片机断电，慢慢停住；开始时同样慢慢动起来
const RAMP: f64 = 0.45;

/// 循环动画走的钟，单位是今天已学的秒数
#[derive(Debug, Clone, Default)]
pub struct Flow {
    base: f64,
    at: f64,
    from: f64,
    to: f64,
}

impl Flow {
    fn part(&self, now: f64) -> f64 {
        ((now - self.at) / RAMP).min(1.0)
    }

    /// 正在慢慢停下或慢慢动起来
    pub fn ramping(&self, now: f64) -> bool {
        self.from != self.to && self.part(now) < 1.0
    }

    /// 现在走多快，1 是正常
    fn rate(&self, now: f64) -> f64 {
        let t = self.part(now);
        self.from + (self.to - self.from) * t * t * (3.0 - 2.0 * t)
    }

    pub fn seconds(&self, now: f64) -> f64 {
        let t = self.part(now);
        let ramp = self.from * t + (self.to - self.from) * (t.powi(3) - t.powi(4) / 2.0);
        self.base + ramp * RAMP + self.to * (now - self.at - RAMP).max(0.0)
    }

    pub fn run(&mut self, on: bool, now: f64) {
        (self.base, self.from) = (self.seconds(now), self.rate(now));
        (self.to, self.at) = (f64::from(u8::from(on)), now);
    }

    /// 直接到某个时刻，不慢慢来
    pub fn jump(&mut self, seconds: f64, on: bool, now: f64) {
        let rate = f64::from(u8::from(on));
        *self = Self {
            base: seconds,
            at: now,
            from: rate,
            to: rate,
        };
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum What {
    X,
    Y,
    Scale,
    ScaleX,
    Rotate,
    Opacity,
    /// 绕横轴翻，度
    Turn,
}

/// 一个能交给系统自己播的动作：横移、下移是物理像素，旋转是度
#[derive(Debug, Clone)]
pub struct Motion {
    pub what: What,
    /// 走到几成时是多少，用什么快慢走过来
    pub keys: Vec<(f32, f32, Curve)>,
    /// 走完一遍多久，什么时候算第 0 秒
    pub seconds: f64,
    pub start: f64,
    pub forever: bool,
}

impl Motion {
    /// 走到几成
    pub fn phase(&self, now: f64) -> f32 {
        let passed = (now - self.start) / self.seconds;
        (if self.forever {
            passed.rem_euclid(1.0)
        } else {
            passed.clamp(0.0, 1.0)
        }) as f32
    }

    pub fn at(&self, now: f64) -> f32 {
        let phase = self.phase(now);
        let next = self
            .keys
            .iter()
            .position(|key| key.0 >= phase)
            .unwrap_or(self.keys.len() - 1)
            .max(1);
        let ((from, a, _), (to, b, curve)) = (self.keys[next - 1], self.keys[next]);
        let k = if to > from {
            (phase - from) / (to - from)
        } else {
            1.0
        };
        a + (b - a) * curve.at(k)
    }
}

/// 开始的时刻差不到一毫秒、或者正好差整数圈，就是同一个动作，不用重来
impl PartialEq for Motion {
    fn eq(&self, other: &Self) -> bool {
        let gap = self.start - other.start;
        let gap = if self.forever {
            gap - (gap / self.seconds).round() * self.seconds
        } else {
            gap
        };
        gap.abs() < 1e-3
            && (self.what, self.seconds, self.forever) == (other.what, other.seconds, other.forever)
            && self.keys == other.keys
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOOK: Timing = Timing {
        seconds: 1.0,
        curve: Curve::LINEAR,
        delay: 0.0,
    };

    #[test]
    fn curve_hits_known_points() {
        let ease = Curve([0.25, 0.1, 0.25, 1.0]);
        assert!((ease.at(0.5) - 0.8024).abs() < 1e-3);
        assert_eq!((ease.at(0.0), ease.at(1.0)), (0.0, 1.0));
        // 回弹的曲线会超过 1
        assert!(Curve([0.34, 1.56, 0.64, 1.0]).at(0.6) > 1.0);
    }

    #[test]
    fn changing_mind_does_not_jump_and_going_back_is_shorter() {
        let mut track = Track::still(vec![0.0]);
        track.go(vec![10.0], LOOK, 0.0);
        assert_eq!(track.at(0.25), [2.5]);
        track.go(vec![0.0], LOOK, 0.25);
        assert_eq!(track.at(0.25), [2.5]);
        assert!(track.live(0.49) && !track.live(0.51));
        assert_eq!(track.at(1.0), [0.0]);
    }

    #[test]
    fn different_shapes_switch_at_once() {
        let mut track = Track::still(vec![]);
        track.go(vec![4.0], LOOK, 0.0);
        assert_eq!(track.at(0.0), [4.0]);
    }

    #[test]
    fn flow_coasts_to_a_stop() {
        let mut flow = Flow::default();
        flow.jump(100.0, true, 0.0);
        assert_eq!(flow.seconds(5.0), 105.0);
        flow.run(false, 5.0);
        assert!(flow.ramping(5.2) && !flow.ramping(5.45));
        assert!((flow.seconds(9.0) - 105.225).abs() < 1e-9);
        // 开始时同样慢慢动起来
        flow.run(true, 9.0);
        assert!(flow.seconds(9.1) - flow.seconds(9.0) < 0.01);
        assert!((flow.seconds(10.45) - 106.45).abs() < 1e-9);
    }

    #[test]
    fn motion_loops_and_holds() {
        let keys = vec![
            (0.0, 0.0, Curve::LINEAR),
            (0.5, 10.0, Curve::LINEAR),
            (1.0, 10.0, Curve::LINEAR),
        ];
        let once = Motion {
            what: What::X,
            keys,
            seconds: 2.0,
            start: 1.0,
            forever: false,
        };
        assert_eq!(
            [0.0, 1.5, 2.5, 9.0].map(|now| once.at(now)),
            [0.0, 5.0, 10.0, 10.0]
        );
        let again = Motion {
            forever: true,
            ..once.clone()
        };
        assert_eq!(again.at(5.5), 5.0);
        assert_eq!(
            again,
            Motion {
                start: 5.0,
                ..again.clone()
            }
        );
        assert_ne!(
            again,
            Motion {
                start: 5.5,
                ..again.clone()
            }
        );
    }
}

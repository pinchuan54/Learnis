//! 按现在的状态叠出每一层的样子：条件、颜色。

use std::collections::HashMap;

use super::format::{Layer, Look, Prop, Skin};
use super::motion::Timing;

/// 条件里能用的名字和现在的值
pub type State = HashMap<String, String>;

/// `open|pin`、`!running&!open`、`flow=ruler`
pub fn holds(condition: &str, state: &State) -> bool {
    let term = |term: &str| {
        let (no, term) = term
            .strip_prefix('!')
            .map_or((false, term), |rest| (true, rest));
        let (name, wanted) = term
            .split_once('=')
            .map_or((term, None), |(n, v)| (n, Some(v)));
        let value = state
            .get(name)
            .unwrap_or_else(|| panic!("条件里有不认识的名字：{name}"));
        let yes = match wanted {
            Some(wanted) => value == wanted,
            None => !matches!(value.as_str(), "" | "false" | "0"),
        };
        yes != no
    };
    condition.split('|').any(|all| all.split('&').all(term))
}

/// 这一刻要变成什么样子，每一项用哪种过渡
pub struct Aim {
    pub look: Look,
    named: HashMap<Prop, String>,
}

/// 位置和大小
fn is_place(prop: Prop) -> bool {
    use Prop::*;
    matches!(
        prop,
        Left | Right | Top | Bottom | Width | Height | Gap | Pad | After
    )
}

impl Aim {
    pub fn new(layer: &Layer, state: &State) -> Self {
        let mut look = layer.look.clone();
        let mut named = layer.own.ease.clone();
        for rule in layer
            .own
            .when
            .iter()
            .filter(|rule| holds(&rule.r#if, state))
        {
            look.cover(&rule.set);
            for &prop in Prop::ALL.iter().filter(|&&prop| rule.set.has(prop)) {
                match rule.with.get(&prop).or(layer.own.ease.get(&prop)) {
                    Some(name) => named.insert(prop, name.clone()),
                    None => named.remove(&prop),
                };
            }
        }
        Self { look, named }
    }

    /// 皮肤写明了这一项的过渡
    pub fn eased(&self, prop: Prop) -> bool {
        self.named.contains_key(&prop)
    }

    pub fn timing(&self, skin: &Skin, prop: Prop) -> Timing {
        use Prop::*;
        let moves = is_place(prop)
            || matches!(
                prop,
                Radius | Path | Box | Thick | Trim | X | Y | Scale | ScaleX | Rotate
            );
        let name = self
            .named
            .get(&prop)
            .map_or(if moves { "move" } else { "look" }, String::as_str);
        *skin
            .timings
            .get(name)
            .unwrap_or_else(|| panic!("没有这种快慢：{name}"))
    }
}

/// 预乘的 sRGB，各分量 0 ~ 1
pub type Rgba = [f32; 4];

pub fn fade(color: Rgba, k: f32) -> Rgba {
    color.map(|v| v * k)
}

/// `top` 叠在 `under` 上
pub fn over(under: Rgba, top: Rgba) -> Rgba {
    std::array::from_fn(|i| top[i] + under[i] * (1.0 - top[3]))
}

/// `accent 20% on bg` 一类的写法；`name` 查颜色名，查到的可以是另一条写法。
/// 颜色本身带着不透明度时，再写百分比是在它上面打折
pub fn color(expr: &str, name: &dyn Fn(&str) -> String) -> Rgba {
    let (front, back) = expr
        .split_once(" on ")
        .map_or((expr, None), |(f, b)| (f, Some(b)));
    let (key, percent) = front.split_once(' ').unwrap_or((front, "100%"));
    let k = percent
        .trim_end_matches('%')
        .parse::<f32>()
        .expect("不透明度")
        / 100.0;
    let base = match key.strip_prefix('#') {
        Some(hex) => {
            let v = u32::from_str_radix(hex, 16).expect("颜色");
            [
                (v >> 16) as f32 / 255.0,
                (v >> 8 & 255) as f32 / 255.0,
                (v & 255) as f32 / 255.0,
                1.0,
            ]
        }
        None => color(&name(key), name),
    };
    let front = fade(base, k);
    back.map_or(front, |back| over(color(back, name), front))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conditions() {
        let on = [
            ("running", "true"),
            ("over", "false"),
            ("level", "2"),
            ("flow", "none"),
            ("h", "true"),
        ];
        let state = on.map(|(k, v)| (k.to_owned(), v.to_owned())).into();
        for (condition, yes) in [
            ("running", true),
            ("!running", false),
            ("running&!over", true),
            ("over|h", true),
            ("over|!h", false),
            ("level=2", true),
            ("!level=2", false),
            ("flow=none&running", true),
            ("flow=pulse", false),
        ] {
            assert_eq!(holds(condition, &state), yes, "{condition}");
        }
    }

    #[test]
    fn colors() {
        let name = |key: &str| match key {
            "fg" => "#ffffff",
            "bg" => "#000000",
            "dim" => "#ffffff 50%",
            _ => "fg 20% on bg",
        };
        let color = |expr| color(expr, &|key| name(key).to_owned());
        assert_eq!(color("fg 20%"), [0.2; 4]);
        assert_eq!(color("dim 50%"), [0.25; 4]);
        assert_eq!(color("mix"), [0.2, 0.2, 0.2, 1.0]);
        assert_eq!(color("#ff0000 50% on bg"), [0.5, 0.0, 0.0, 1.0]);
    }
}

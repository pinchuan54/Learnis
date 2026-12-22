//! 计划颜色和超时色，浅色、深色各一套，和主窗口的 `src/styles/palette.css` 一致（测试会核对）。

/// （计划颜色名，浅色，深色）
const PLAN: [(&str, &str, &str); 9] = [
    ("blue", "#007aff", "#0a84ff"),
    ("purple", "#af52de", "#bf5af2"),
    ("pink", "#ff2d55", "#ff375f"),
    ("red", "#ff3b30", "#ff453a"),
    ("orange", "#ff9500", "#ff9f0a"),
    ("yellow", "#ffcc00", "#ffd60a"),
    ("green", "#34c759", "#30d158"),
    ("teal", "#30b0c7", "#40c8e0"),
    ("gray", "#8e8e93", "#98989d"),
];

/// 学过目标后第 1 ~ 3 轮的颜色，一轮比一轮深：超时橙和更深的橙红（浅色 `#c2410c`、深色 `#ff453a`）
/// 按 0%、40%、75% 在 oklab 里混出来
const OVER: [(&str, &str); 3] = [
    ("#ff9500", "#ff9f0a"),
    ("#e77407", "#ff8029"),
    ("#d1570b", "#ff6035"),
];

pub fn plan(name: &str, dark: bool) -> &'static str {
    let (_, light_color, dark_color) = PLAN
        .iter()
        .find(|(known, ..)| *known == name)
        .unwrap_or(&PLAN[0]);
    if dark { dark_color } else { light_color }
}

/// `level` 从 1 算起，超过 3 的都算第 3 轮
pub fn over(level: u8, dark: bool) -> &'static str {
    let (light_color, dark_color) = OVER[usize::from(level.clamp(1, 3)) - 1];
    if dark { dark_color } else { light_color }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::plans::COLORS;

    #[test]
    fn same_as_the_main_window_palette() {
        let css = include_str!("../../../src/styles/palette.css");
        let (light, dark) = css.split_once(":root[data-theme='dark']").unwrap();
        let has = |part: &str, name: &str, color: &str| {
            assert!(
                part.contains(&format!("--{name}: {color};")),
                "{name} {color}"
            );
        };
        for name in COLORS {
            has(light, &format!("plan-{name}"), plan(name, false));
            has(dark, &format!("plan-{name}"), plan(name, true));
        }
        has(light, "status-overtime", over(1, false));
        has(dark, "status-overtime", over(1, true));
        assert_eq!(PLAN.len(), COLORS.len());
    }
}

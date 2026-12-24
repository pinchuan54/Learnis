//! 应用设置：整体以 JSON 保存，新增字段有默认值，旧数据可以直接读取。

use std::collections::BTreeMap;

use rusqlite::{Connection, OptionalExtension, params};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::error::{AppError, AppResult};
use crate::time::{SYSTEM_TIMEZONE, validate_timezone};

const SETTINGS_KEY: &str = "app";

/// 未达标时长的默认处理方式
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum ShortfallDefault {
    /// 挂起，等用户手动处理
    #[default]
    Suspend,
    /// 自动均分到后续学习日
    Spread,
    /// 自动全部加到下一个学习日
    NextDay,
}

/// 计时器默认显示方式
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum TimerDisplay {
    /// 倒计时：今日目标 - 已学
    #[default]
    CountDown,
    /// 正计时：今天已学
    CountUp,
}

/// 悬浮窗配色：单独设置，和 Learnis 主程序的外观无关
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum FloatSkin {
    /// 白
    Light,
    /// 黑（v0.2.6 的「灵动岛黑」读成这个）
    #[serde(alias = "island")]
    Dark,
    /// 跟随系统的浅色 / 深色（v0.2.6 的「跟随外观」读成这个）
    #[default]
    #[serde(alias = "follow")]
    System,
}

/// 主窗口的系统材质（Windows 11）
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum WindowMaterial {
    /// 取桌面壁纸的颜色，静态
    #[default]
    Mica,
    /// 模糊窗口后面的内容
    Acrylic,
    /// 不用系统材质，窗口直接透出桌面（不模糊，不受系统「透明效果」开关影响）
    None,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// `system` 或 IANA 时区名，决定「哪一天」与日界线
    pub timezone: String,
    pub shortfall_default: ShortfallDefault,
    /// 倒计时归零（今天的目标学完）时提醒，由用户选择继续或暂停；计时从不自动停下。
    /// 取代旧版的 `countdownEnd`（自动暂停 / 继续计时），旧数据里的该字段读取时忽略。
    pub countdown_reminder: bool,
    /// 主窗口的计时器用哪个皮肤（`skins/` 里的文件名）。没有这个皮肤时由用它的地方换成第一个
    pub timer_style: String,
    pub timer_display: TimerDisplay,
    /// 开始 / 暂停计时的全局快捷键
    pub toggle_hotkey: String,
    /// 关闭窗口时缩到托盘：计时中按 `float_auto` 换成悬浮窗。关着时也不退出，只是不出现悬浮窗
    pub close_to_tray: bool,
    /// 关闭窗口后藏着留几分钟，再打开不用从头建。0 是马上释放，空是一直留着
    pub keep_minutes: Option<i64>,
    /// 静默启动：开机自启时不显示窗口，只在托盘运行
    pub silent_start: bool,
    /// 每次启动时打开悬浮窗（和静默启动各自独立）
    pub float_on_start: bool,
    /// 单次计时超过多少分钟提醒，0 表示不提醒
    pub long_session_minutes: i64,
    /// 离开电脑时自动暂停计时，回来后选择保留或扣除离开的时间
    pub away_pause: bool,
    /// 键鼠多少分钟没动算离开
    pub away_minutes: i64,
    /// 扣除离开的时间后，从现在接着计时；关掉就保持暂停
    pub away_continue: bool,
    /// 月历下方显示图例（各颜色的含义）
    pub show_calendar_legend: bool,
    /// 顶部导航左上角显示应用名称（关闭后只显示标志）
    pub show_app_name: bool,
    /// 计时中把主窗口关到托盘或最小化时，自动出现悬浮窗
    pub float_auto: bool,
    /// 显示 / 隐藏悬浮窗的全局快捷键
    pub float_hotkey: String,
    /// 悬浮窗用哪个皮肤
    pub float_form: String,
    /// 皮肤自己的选项，按名字存；没存过的用皮肤里写的默认值
    pub skin_options: BTreeMap<String, Value>,
    pub float_skin: FloatSkin,
    /// 悬浮窗大小，百分比
    pub float_scale: i64,
    /// 悬停时显示拖角（在贴边方向的对角），拖它缩放
    pub float_grip: bool,
    /// 鼠标离开一会儿后变成半透明
    pub float_dim: bool,
    /// 锁定位置，拖不动
    pub float_locked: bool,
    pub window_material: WindowMaterial,
    /// 窗口不透明度，百分比：0 是系统材质本来的样子，100 完全不透明
    pub window_opacity: i64,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            timezone: SYSTEM_TIMEZONE.into(),
            shortfall_default: ShortfallDefault::default(),
            countdown_reminder: true,
            timer_style: "digital".into(),
            timer_display: TimerDisplay::default(),
            toggle_hotkey: "Ctrl+Shift+F12".into(),
            close_to_tray: true,
            keep_minutes: Some(10),
            silent_start: false,
            float_on_start: false,
            long_session_minutes: 180,
            away_pause: true,
            away_minutes: 10,
            away_continue: true,
            show_calendar_legend: true,
            show_app_name: true,
            float_auto: true,
            float_hotkey: "Ctrl+Shift+F11".into(),
            float_form: "minimal".into(),
            skin_options: BTreeMap::new(),
            float_skin: FloatSkin::default(),
            float_scale: 100,
            float_grip: false,
            float_dim: false,
            float_locked: false,
            window_material: WindowMaterial::default(),
            window_opacity: 0,
        }
    }
}

/// 多少分钟没动算离开的范围
pub const AWAY_MINUTES_RANGE: std::ops::RangeInclusive<i64> = 3..=60;

/// 悬浮窗大小的范围（百分比）
pub const FLOAT_SCALE_RANGE: std::ops::RangeInclusive<i64> = 80..=200;

impl Settings {
    fn validate(&self) -> AppResult<()> {
        validate_timezone(&self.timezone)?;
        if !(0..=24 * 60).contains(&self.long_session_minutes) {
            return Err(AppError::invalid("长时间计时提醒需在 0 ~ 1440 分钟之间"));
        }
        if self
            .keep_minutes
            .is_some_and(|minutes| !(0..=24 * 60).contains(&minutes))
        {
            return Err(AppError::invalid("关闭窗口后保留需在 0 ~ 1440 分钟之间"));
        }
        if !AWAY_MINUTES_RANGE.contains(&self.away_minutes) {
            return Err(AppError::invalid("离开时长需在 3 ~ 60 分钟之间"));
        }
        for hotkey in [&self.toggle_hotkey, &self.float_hotkey] {
            let hotkey = hotkey.trim();
            if hotkey.is_empty() || hotkey.chars().count() > 50 {
                return Err(AppError::invalid("快捷键格式不正确"));
            }
        }
        if !FLOAT_SCALE_RANGE.contains(&self.float_scale) {
            return Err(AppError::invalid("悬浮窗大小需在 80% ~ 200% 之间"));
        }
        if !(0..=100).contains(&self.window_opacity) {
            return Err(AppError::invalid("窗口不透明度需在 0% ~ 100% 之间"));
        }
        Ok(())
    }
}

/// 按键读一份存着的内容，设置和其他要记住的状态（如悬浮窗的位置）各用各的键；没存过或内容损坏时为空
pub fn load<T: DeserializeOwned>(conn: &Connection, key: &str) -> AppResult<Option<T>> {
    let stored: Option<String> = conn
        .query_row("SELECT value FROM settings WHERE key = ?1", [key], |row| {
            row.get(0)
        })
        .optional()?;
    Ok(stored.and_then(|json| serde_json::from_str(&json).ok()))
}

pub fn save<T: Serialize>(conn: &Connection, key: &str, value: &T) -> AppResult<()> {
    let json = serde_json::to_string(value).map_err(|err| AppError::Internal(err.to_string()))?;
    conn.execute(
        "INSERT INTO settings (key, value) VALUES (?1, ?2)
         ON CONFLICT (key) DO UPDATE SET value = excluded.value",
        params![key, json],
    )?;
    Ok(())
}

/// v0.3.8 及以前，皮肤的选项各占一项设置
const OLD_OPTIONS: [(&str, &str); 4] = [
    ("floatFlow", "flow"),
    ("floatProgress", "today"),
    ("floatFlipProgress", "line"),
    ("floatPinButton", "pin"),
];

/// 读取设置；尚未保存过或内容损坏时返回默认值
pub fn get(conn: &Connection) -> AppResult<Settings> {
    let mut stored: Map<String, Value> = load(conn, SETTINGS_KEY)?.unwrap_or_default();
    if !stored.contains_key("skinOptions") {
        let old = |(old, new): (&str, &str)| Some((new.to_owned(), stored.get(old)?.clone()));
        let options: Map<_, _> = OLD_OPTIONS.into_iter().filter_map(old).collect();
        stored.insert("skinOptions".into(), options.into());
    }
    Ok(serde_json::from_value(stored.into()).unwrap_or_default())
}

/// 按字段合并更新：`patch` 中出现的字段覆盖原值，皮肤的选项一项一项合并
pub fn update(conn: &Connection, patch: &Value) -> AppResult<Settings> {
    let Value::Object(patch) = patch else {
        return Err(AppError::invalid("设置格式不正确"));
    };
    let mut merged =
        serde_json::to_value(get(conn)?).map_err(|err| AppError::Internal(err.to_string()))?;
    let Value::Object(fields) = &mut merged else {
        return Err(AppError::Internal("设置序列化结果不是对象".into()));
    };
    for (key, value) in patch {
        match (fields.get_mut(key), value) {
            (Some(Value::Object(old)), Value::Object(new)) => old.extend(new.clone()),
            (Some(old), new) => *old = new.clone(),
            (None, _) => return Err(AppError::invalid(format!("未知的设置项：{key}"))),
        }
    }
    let settings: Settings = serde_json::from_value(merged)
        .map_err(|err| AppError::invalid(format!("设置值不正确：{err}")))?;
    settings.validate()?;
    save(conn, SETTINGS_KEY, &settings)?;
    Ok(settings)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::testing::conn;
    use serde_json::json;

    #[test]
    fn defaults_when_empty() {
        let conn = conn();
        assert_eq!(get(&conn).unwrap(), Settings::default());
    }

    #[test]
    fn partial_update_merges_fields() {
        let conn = conn();
        let updated = update(
            &conn,
            &json!({ "timezone": "Asia/Shanghai", "timerStyle": "analog" }),
        )
        .unwrap();
        assert_eq!(updated.timezone, "Asia/Shanghai");
        assert_eq!(updated.timer_style, "analog");
        assert!(updated.countdown_reminder);
        assert_eq!(get(&conn).unwrap(), updated);
    }

    #[test]
    fn settings_saved_by_older_versions_get_new_defaults() {
        let conn = conn();
        conn.execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2)",
            params![
                SETTINGS_KEY,
                r#"{"timezone":"Asia/Shanghai","closeToTray":false}"#
            ],
        )
        .unwrap();
        let settings = get(&conn).unwrap();
        assert_eq!(settings.timezone, "Asia/Shanghai");
        assert!(!settings.close_to_tray);
        assert_eq!(settings.keep_minutes, Some(10));
        assert!(!settings.silent_start);
        assert!(!settings.float_on_start);
        assert!(settings.show_calendar_legend);
        assert!(settings.show_app_name);
        assert!(settings.away_pause);
        assert_eq!(settings.away_minutes, 10);
        assert!(settings.away_continue);
        assert_eq!(settings.window_material, WindowMaterial::Mica);
        assert_eq!(settings.window_opacity, 0);

        let updated = update(&conn, &json!({ "silentStart": true })).unwrap();
        assert!(updated.silent_start);
        assert_eq!(updated.timezone, "Asia/Shanghai");

        let updated = update(&conn, &json!({ "windowMaterial": "none" })).unwrap();
        assert_eq!(updated.window_material, WindowMaterial::None);

        let updated = update(&conn, &json!({ "showCalendarLegend": false })).unwrap();
        assert!(!updated.show_calendar_legend);
        assert!(!get(&conn).unwrap().show_calendar_legend);

        update(&conn, &json!({ "awayContinue": false })).unwrap();
        assert!(!get(&conn).unwrap().away_continue);
    }

    #[test]
    fn a_closed_window_can_be_kept_forever() {
        let conn = conn();
        for minutes in [None, Some(0), Some(60)] {
            update(&conn, &json!({ "keepMinutes": minutes })).unwrap();
            assert_eq!(get(&conn).unwrap().keep_minutes, minutes);
        }
        assert!(update(&conn, &json!({ "keepMinutes": -1 })).is_err());
    }

    #[test]
    fn old_countdown_end_setting_becomes_reminder() {
        // 旧版的「自动暂停并提醒 / 继续计时」都改为「提醒，计时继续」
        for old in ["pause", "continue"] {
            let conn = conn();
            conn.execute(
                "INSERT INTO settings (key, value) VALUES (?1, ?2)",
                params![
                    SETTINGS_KEY,
                    format!(r#"{{"countdownEnd":"{old}","timerStyle":"analog"}}"#)
                ],
            )
            .unwrap();
            let settings = get(&conn).unwrap();
            assert!(settings.countdown_reminder);
            assert_eq!(settings.timer_style, "analog");

            // 保存后旧字段被移除，也不能再单独修改
            update(&conn, &json!({ "countdownReminder": false })).unwrap();
            let stored: String = conn
                .query_row(
                    "SELECT value FROM settings WHERE key = ?1",
                    [SETTINGS_KEY],
                    |row| row.get(0),
                )
                .unwrap();
            assert!(!stored.contains("countdownEnd"));
            assert!(!get(&conn).unwrap().countdown_reminder);
            assert!(update(&conn, &json!({ "countdownEnd": "pause" })).is_err());
        }
    }

    #[test]
    fn rejects_invalid_values() {
        let conn = conn();
        assert!(update(&conn, &json!({ "timezone": "Mars/Base" })).is_err());
        assert!(update(&conn, &json!({ "timerStyle": 1 })).is_err());
        assert!(update(&conn, &json!({ "unknownKey": 1 })).is_err());
        assert!(update(&conn, &json!({ "longSessionMinutes": -5 })).is_err());
        assert!(update(&conn, &json!("not an object")).is_err());
        assert!(update(&conn, &json!({ "floatScale": 79 })).is_err());
        assert!(update(&conn, &json!({ "floatScale": 201 })).is_err());
        assert!(update(&conn, &json!({ "skinOptions": "ruler" })).is_err());
        assert!(update(&conn, &json!({ "windowOpacity": 101 })).is_err());
        assert!(update(&conn, &json!({ "windowMaterial": "glass" })).is_err());
        assert!(update(&conn, &json!({ "floatHotkey": " " })).is_err());
        assert!(update(&conn, &json!({ "awayMinutes": 2 })).is_err());
        assert!(update(&conn, &json!({ "awayMinutes": 61 })).is_err());
        assert_eq!(get(&conn).unwrap(), Settings::default());
    }

    #[test]
    fn skin_options_merge_one_by_one_and_take_over_the_old_settings() {
        let conn = conn();
        conn.execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2)",
            params![
                SETTINGS_KEY,
                r#"{"floatForm":"flip","floatFlow":"pulse","floatProgress":false,"floatFlipProgress":true}"#
            ],
        )
        .unwrap();
        let settings = get(&conn).unwrap();
        assert_eq!(settings.float_form, "flip");
        let old = json!({ "flow": "pulse", "line": true, "today": false });
        assert_eq!(json!(settings.skin_options), old);

        let updated = update(&conn, &json!({ "skinOptions": { "flow": "none" } })).unwrap();
        let new = json!({ "flow": "none", "line": true, "today": false });
        assert_eq!(json!(updated.skin_options), new);
        assert_eq!(get(&conn).unwrap(), updated);
    }

    #[test]
    fn float_settings_default_and_update() {
        let conn = conn();
        // 旧版本保存的设置里没有悬浮窗字段，读出来是默认值
        conn.execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2)",
            params![SETTINGS_KEY, r#"{"timezone":"Asia/Shanghai"}"#],
        )
        .unwrap();
        let settings = get(&conn).unwrap();
        assert!(settings.float_auto);
        assert_eq!(settings.float_hotkey, "Ctrl+Shift+F11");
        assert_eq!(settings.float_form, "minimal");
        assert!(settings.skin_options.is_empty());
        assert_eq!(settings.float_scale, 100);

        let updated = update(
            &conn,
            &json!({
                "floatForm": "dial",
                "floatSkin": "light",
                "floatScale": 150,
                "floatLocked": true
            }),
        )
        .unwrap();
        assert_eq!(updated.float_form, "dial");
        assert_eq!(updated.float_skin, FloatSkin::Light);
        assert_eq!(updated.float_scale, 150);
        assert!(updated.float_locked);
        assert_eq!(updated.timezone, "Asia/Shanghai");
    }

    #[test]
    fn float_skin_reads_values_saved_by_v0_2_6() {
        let conn = conn();
        for (saved, skin) in [("island", FloatSkin::Dark), ("follow", FloatSkin::System)] {
            let json = format!(r#"{{"timezone":"Asia/Shanghai","floatSkin":"{saved}"}}"#);
            conn.execute(
                "INSERT INTO settings (key, value) VALUES (?1, ?2)
                 ON CONFLICT (key) DO UPDATE SET value = excluded.value",
                params![SETTINGS_KEY, json],
            )
            .unwrap();
            let settings = get(&conn).unwrap();
            assert_eq!(settings.float_skin, skin);
            // 其他设置照常读出，不会因为旧值退回默认
            assert_eq!(settings.timezone, "Asia/Shanghai");
        }
        assert_eq!(Settings::default().float_skin, FloatSkin::System);
    }
}

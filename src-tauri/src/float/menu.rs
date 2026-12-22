//! 悬浮窗的右键菜单（系统原生菜单，和托盘菜单一个样子）。
//! 改设置的项，编号就是要改的内容，选中后照着改。

use serde_json::{Value, json};
use tauri::menu::{
    CheckMenuItem, IsMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu,
};
use tauri::{AppHandle, Emitter, Manager, Runtime, WebviewWindow};

use crate::db::Db;
use crate::desktop;
use crate::domain::settings;
use crate::error::AppResult;

const SET: &str = "float-set:";
const OPEN: &str = "float-open-main";
const HIDE: &str = "float-hide";
const SETTINGS: &str = "float-settings";

const FORMS: [(&str, &str); 3] = [("minimal", "极简"), ("flip", "翻页"), ("dial", "小圆表")];
const FLOWS: [(&str, &str); 4] = [
    ("ruler", "刻度带"),
    ("minuteLine", "分钟线"),
    ("pulse", "秒脉搏"),
    ("none", "不显示"),
];
const SCALES: [i64; 5] = [80, 100, 125, 150, 200];

/// 在鼠标处弹出，选完或关掉才返回
pub fn show<R: Runtime>(app: &AppHandle<R>, window: &WebviewWindow<R>) -> AppResult<()> {
    let settings = app.state::<Db>().with(|conn| settings::get(conn))?;
    let menu = json!(settings);
    build(app, &menu)
        .and_then(|menu| window.popup_menu(&menu))
        .map_err(|err| crate::error::AppError::Internal(format!("打不开悬浮窗的菜单：{err}")))
}

/// `settings` 是现在的全部设置，当前项打勾
fn build<R: Runtime>(app: &AppHandle<R>, settings: &Value) -> tauri::Result<Menu<R>> {
    let item = |id, text| MenuItem::with_id(app, id, text, true, None::<&str>);
    let set = |text: &str, key: &str, value: Value, checked| {
        let id = format!("{SET}{}", json!({ key: value }));
        CheckMenuItem::with_id(app, id, text, true, checked, None::<&str>)
    };
    let choices = |title, key: &str, options: Vec<(String, Value)>| {
        let items = options
            .into_iter()
            .map(|(text, value)| {
                let checked = settings[key] == value;
                set(&text, key, value, checked)
            })
            .collect::<tauri::Result<Vec<_>>>()?;
        let items: Vec<&dyn IsMenuItem<R>> = items.iter().map(|item| item as _).collect();
        Submenu::with_items(app, title, true, &items)
    };
    let named = |options: &[(&str, &str)]| {
        options
            .iter()
            .map(|(value, text)| (text.to_string(), json!(value)))
            .collect()
    };
    let switch = |text, key: &str| {
        let on = settings[key] == true;
        set(text, key, json!(!on), on)
    };
    let sizes = SCALES
        .iter()
        .map(|scale| (format!("{scale}%"), json!(scale)))
        .collect();
    let line = || PredefinedMenuItem::separator(app);
    Menu::with_items(
        app,
        &[
            &item(OPEN, "打开 Learnis")?,
            &item(HIDE, "隐藏悬浮窗")?,
            &line()?,
            &choices("形态", "floatForm", named(&FORMS))?,
            &choices("时间流逝感", "floatFlow", named(&FLOWS))?,
            &choices("大小", "floatScale", sizes)?,
            &line()?,
            &switch("显示拖角", "floatGrip")?,
            &switch("锁定位置", "floatLocked")?,
            &item(SETTINGS, "悬浮窗设置…")?,
        ],
    )
}

pub fn on_event<R: Runtime>(app: &AppHandle<R>, event: &MenuEvent) {
    let id = event.id().as_ref();
    if let Some(patch) = id.strip_prefix(SET) {
        super::save(app, |_| serde_json::from_str(patch).unwrap_or_default());
        return;
    }
    match id {
        OPEN => desktop::show_main_window(app),
        HIDE => super::close(app),
        SETTINGS => {
            desktop::show_main_window(app);
            let _ = app.emit_to("main", "navigate", "/settings/float");
        }
        _ => {}
    }
}

//! 悬浮窗的右键菜单（系统原生菜单，和托盘菜单一个样子）。
//! 改设置的项，编号就是要改的内容，选中后照着改。

use serde_json::{Value, json};
use tauri::menu::{CheckMenuItem, IsMenuItem, Menu, PredefinedMenuItem, Submenu};
use tauri::{AppHandle, Manager, Runtime, WebviewWindow};

use crate::db::Db;
use crate::desktop::main_window;
use crate::domain::settings;
use crate::error::{AppError, AppResult};
use crate::platform::MenuItem;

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

/// 有哪些项，当前的打勾
pub fn items<R: Runtime>(app: &AppHandle<R>) -> AppResult<Vec<MenuItem>> {
    let settings = app.state::<Db>().with(|conn| settings::get(conn))?;
    Ok(list(&json!(settings)))
}

fn list(settings: &Value) -> Vec<MenuItem> {
    let item = |id: &str, text: &str| MenuItem {
        id: id.into(),
        text: text.into(),
        ..MenuItem::default()
    };
    let set = |text: &str, key: &str, value: Value, checked| MenuItem {
        checked: Some(checked),
        ..item(&format!("{SET}{}", json!({ key: value })), text)
    };
    let choices = |title, key: &str, options: Vec<(String, Value)>| {
        let one = |(text, value): (String, Value)| {
            let checked = settings[key] == value;
            set(&text, key, value, checked)
        };
        MenuItem {
            items: options.into_iter().map(one).collect(),
            ..item("", title)
        }
    };
    let named = |options: &[(&str, &str)]| {
        let one = |(value, text): &(&str, &str)| (text.to_string(), json!(value));
        options.iter().map(one).collect()
    };
    let switch = |text, key: &str| {
        let on = settings[key] == true;
        set(text, key, json!(!on), on)
    };
    let sizes = SCALES.map(|scale| (format!("{scale}%"), json!(scale)));
    vec![
        item(OPEN, "打开 Learnis"),
        item(HIDE, "隐藏悬浮窗"),
        MenuItem::default(),
        choices("形态", "floatForm", named(&FORMS)),
        choices("时间流逝感", "floatFlow", named(&FLOWS)),
        choices("大小", "floatScale", sizes.into()),
        MenuItem::default(),
        switch("显示拖角", "floatGrip"),
        switch("锁定位置", "floatLocked"),
        item(SETTINGS, "悬浮窗设置…"),
    ]
}

/// 用窗口库的菜单弹出（网页画面用），选完或关掉才返回
pub fn popup<R: Runtime>(window: &WebviewWindow<R>, items: &[MenuItem]) -> AppResult<()> {
    let app = window.app_handle();
    build(app, items)
        .and_then(|items| Menu::with_items(app, &borrow(&items)))
        .and_then(|menu| window.popup_menu(&menu))
        .map_err(|err| AppError::Internal(format!("打不开悬浮窗的菜单：{err}")))
}

type Built<R> = Vec<Box<dyn IsMenuItem<R>>>;

fn borrow<R: Runtime>(items: &Built<R>) -> Vec<&dyn IsMenuItem<R>> {
    items.iter().map(|item| &**item).collect()
}

fn build<R: Runtime>(app: &AppHandle<R>, items: &[MenuItem]) -> tauri::Result<Built<R>> {
    let accelerator = None::<&str>;
    let one = |item: &MenuItem| -> tauri::Result<Box<dyn IsMenuItem<R>>> {
        let MenuItem {
            id,
            text,
            checked,
            items,
        } = item;
        Ok(if text.is_empty() {
            Box::new(PredefinedMenuItem::separator(app)?)
        } else if !items.is_empty() {
            let items = build(app, items)?;
            Box::new(Submenu::with_items(app, text, true, &borrow(&items))?)
        } else if let Some(checked) = *checked {
            Box::new(CheckMenuItem::with_id(
                app,
                id,
                text,
                true,
                checked,
                accelerator,
            )?)
        } else {
            Box::new(tauri::menu::MenuItem::with_id(
                app,
                id,
                text,
                true,
                accelerator,
            )?)
        })
    };
    items.iter().map(one).collect()
}

/// 选了一项
pub fn pick<R: Runtime>(app: &AppHandle<R>, id: &str) {
    if let Some(patch) = id.strip_prefix(SET) {
        super::save(app, |_| serde_json::from_str(patch).unwrap_or_default());
        return;
    }
    match id {
        OPEN => main_window::show(app),
        HIDE => super::close(app),
        SETTINGS => main_window::show_page(app, "/settings/float"),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::settings::Settings;

    #[test]
    fn ticks_what_is_in_use_and_carries_the_change() {
        let menu = list(&json!(Settings::default()));
        let submenu = |title: &str| {
            let found = menu.iter().find(|item| item.text == title).unwrap();
            let ticked = found.items.iter().filter(|item| item.checked == Some(true));
            ticked.map(|item| item.text.as_str()).collect::<Vec<_>>()
        };
        assert_eq!(submenu("形态"), ["极简"]);
        assert_eq!(submenu("时间流逝感"), ["刻度带"]);
        assert_eq!(submenu("大小"), ["100%"]);
        let lock = menu.iter().find(|item| item.text == "锁定位置").unwrap();
        assert_eq!(lock.checked, Some(false));
        assert_eq!(lock.id, r#"float-set:{"floatLocked":true}"#);
    }
}

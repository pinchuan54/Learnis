//! 悬浮窗的右键菜单（系统原生菜单，和托盘菜单一个样子）。
//! 改设置的项，编号就是要改的内容，选中后照着改。

use serde_json::{Value, json};
use tauri::menu::{CheckMenuItem, IsMenuItem, Menu, PredefinedMenuItem, Submenu};
use tauri::{AppHandle, Manager, Runtime, WebviewWindow};

use crate::db::Db;
use crate::desktop::main_window;
use crate::domain::settings::{self, Settings};
use crate::error::{AppError, AppResult};
use crate::platform::MenuItem;
use crate::skin;

const SET: &str = "float-set:";
const OPEN: &str = "float-open-main";
const HIDE: &str = "float-hide";
const SETTINGS: &str = "float-settings";

const SCALES: [i64; 5] = [80, 100, 125, 150, 200];

/// 有哪些项，当前的打勾
pub fn items<R: Runtime>(app: &AppHandle<R>) -> AppResult<Vec<MenuItem>> {
    let settings = app.state::<Db>().with(|conn| settings::get(conn))?;
    Ok(list(&settings))
}

fn list(settings: &Settings) -> Vec<MenuItem> {
    let item = |id: &str, text: &str| MenuItem {
        id: id.into(),
        text: text.into(),
        ..MenuItem::default()
    };
    let set = |text: &str, patch: Value, checked| MenuItem {
        checked: Some(checked),
        ..item(&format!("{SET}{patch}"), text)
    };
    let group = |title: &str, items| MenuItem {
        items,
        ..item("", title)
    };
    let switch = |text, key: &str, on: bool| set(text, json!({ key: !on }), on);

    let (form, skin) = skin::chosen(&settings.float_form);
    let forms = skin::for_float().into_iter().map(|(name, skin)| {
        let patch = json!({ "floatForm": name });
        set(&skin.name, patch, name == form)
    });
    // 皮肤自己的选项里，几个里选一个的那些；开关在设置页里
    let chosen = skin.choose(&settings.skin_options);
    let several = skin.options.iter().filter(|(_, o)| !o.choices.is_empty());
    let options = several.map(|(key, option)| {
        let one = |(value, text): &(String, String)| {
            let patch = json!({ "skinOptions": { key: value } });
            set(text, patch, chosen[key] == *value)
        };
        group(&option.label, option.choices.iter().map(one).collect())
    });
    let sizes = SCALES.map(|scale| {
        let patch = json!({ "floatScale": scale });
        set(&format!("{scale}%"), patch, settings.float_scale == scale)
    });

    let mut all = vec![
        item(OPEN, "打开 Learnis"),
        item(HIDE, "隐藏悬浮窗"),
        MenuItem::default(),
        group("形态", forms.collect()),
    ];
    all.extend(options);
    all.extend([
        group("大小", sizes.into()),
        MenuItem::default(),
        switch("显示拖角", "floatGrip", settings.float_grip),
        switch("锁定位置", "floatLocked", settings.float_locked),
        item(SETTINGS, "悬浮窗设置…"),
    ]);
    all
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

    fn find<'a>(menu: &'a [MenuItem], title: &str) -> Option<&'a MenuItem> {
        menu.iter().find(|item| item.text == title)
    }

    /// 名字、是不是打着勾、选中后改什么
    fn listed(menu: &[MenuItem], title: &str) -> Vec<(String, bool, String)> {
        let one = |item: &MenuItem| {
            let patch = item.id.strip_prefix(SET).unwrap().to_owned();
            (item.text.clone(), item.checked == Some(true), patch)
        };
        let group = find(menu, title).unwrap();
        group.items.iter().map(one).collect()
    }

    #[test]
    fn ticks_what_is_in_use_and_carries_the_change() {
        let menu = list(&Settings::default());
        let forms = listed(&menu, "形态");
        assert_eq!(
            forms[0],
            ("极简".into(), true, r#"{"floatForm":"minimal"}"#.into())
        );
        assert_eq!(
            forms[1],
            ("翻页".into(), false, r#"{"floatForm":"flip"}"#.into())
        );
        let flows = listed(&menu, "时间流逝感");
        let pulse = r#"{"skinOptions":{"flow":"pulse"}}"#;
        assert!(flows[0].1 && flows[0].0 == "刻度带");
        assert_eq!(flows[2], ("秒脉搏".into(), false, pulse.into()));
        assert!(listed(&menu, "大小")[1].1);
        let lock = find(&menu, "锁定位置").unwrap();
        assert_eq!(lock.checked, Some(false));
        assert_eq!(lock.id, r#"float-set:{"floatLocked":true}"#);
    }

    #[test]
    fn lists_only_the_options_of_the_skin_in_use() {
        let menu = list(&Settings {
            float_form: "flip".into(),
            ..Settings::default()
        });
        assert!(listed(&menu, "形态")[1].1);
        assert!(find(&menu, "时间流逝感").is_none());
    }
}

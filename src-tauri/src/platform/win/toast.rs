//! 带提示音、停留在屏幕上直到处理、带按钮的通知。
//! 通知插件不支持这些选项，所以直接使用它底层的 notify-rust。

use std::path::Path;

use notify_rust::{Notification, NotificationResponse, Timeout, Urgency};
use tauri::{AppHandle, Runtime};

use crate::platform::Reply;

/// `actions` 是（标识, 按钮文字）。返回这个平台有没有这种通知，发失败了也算有
pub fn notify_with_actions<R: Runtime>(
    app: &AppHandle<R>,
    title: &str,
    body: &str,
    actions: &[(&str, &str)],
    reply: impl Fn(Reply) + Send + 'static,
) -> bool {
    let mut toast = Notification::new();
    toast
        .summary(title)
        .body(body)
        .sound_name("Reminder")
        // 长时间显示；Critical 对应 Windows 的提醒场景，停留在屏幕上直到用户处理
        .timeout(Timeout::Never)
        .urgency(Urgency::Critical);
    for (id, label) in actions {
        toast.action(id, label);
    }
    if let Some(app_id) = installed_app_id(app) {
        toast.app_id(&app_id);
    }

    let handle = match toast.show() {
        Ok(handle) => handle,
        Err(err) => {
            // 界面里的卡片和任务栏闪烁仍然有效
            eprintln!("发送系统通知失败：{err}");
            return true;
        }
    };
    let spawned = std::thread::Builder::new()
        .name("alert".into())
        .spawn(move || {
            let _ = handle.wait_for_response(|response: &NotificationResponse| {
                reply(match response {
                    NotificationResponse::Action(action) => Reply::Action(action),
                    NotificationResponse::Default => Reply::Open,
                    _ => Reply::Dismissed,
                });
            });
        });
    if let Err(err) = spawned {
        eprintln!("等待系统通知的响应失败：{err}");
    }
    true
}

/// 安装版用应用标识显示通知（安装程序已在开始菜单快捷方式里登记）；
/// 开发构建没有登记，返回 `None`，由 notify-rust 借用 PowerShell 的标识。与通知插件的做法一致。
fn installed_app_id<R: Runtime>(app: &AppHandle<R>) -> Option<String> {
    let exe = tauri::utils::platform::current_exe().ok()?;
    let dir = exe.parent()?;
    let dev_build = ["debug", "release"]
        .iter()
        .any(|profile| dir.ends_with(Path::new("target").join(profile)));
    (!dev_build).then(|| app.config().identifier.clone())
}

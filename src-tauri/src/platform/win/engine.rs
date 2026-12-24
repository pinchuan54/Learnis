//! 网页引擎自己的开关，Tauri 没有的那些。

use tauri::{Runtime, WebviewWindow};
use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
    ICoreWebView2_19,
};
use windows_core::Interface;

/// 让网页引擎把用不着的内存交出来，页面照样在跑；要看时再调回来。
/// 主窗口藏着时从约 120 MB 降到约 30 MB（#135）。引擎太旧没有这个开关时不变
pub fn save_memory<R: Runtime>(window: &WebviewWindow<R>, on: bool) {
    let level = if on {
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
    } else {
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
    };
    let _ = window.with_webview(move |webview| {
        // SAFETY：Tauri 在主线程上调这里，拿到的引擎还活着；只设一个选项，不留指针
        let _ = unsafe {
            webview
                .controller()
                .CoreWebView2()
                .and_then(|engine| engine.cast::<ICoreWebView2_19>())
                .and_then(|engine| engine.SetMemoryUsageTargetLevel(level))
        };
    });
}

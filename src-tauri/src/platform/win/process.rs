//! 进程自己的设置。

use windows::Win32::System::Threading::{
    ProcessExtensionPointDisablePolicy, SetProcessMitigationPolicy,
};

/// 不让别的软件把自己的代码装进来（全局钩子一类，常见的是显示帧率、录屏的软件）。
/// 装进来的会跟着占内存、拖慢画面；网页窗口在另外的进程里，输入法不受影响。要在建窗口之前调用
pub fn refuse_hooks() {
    // 只有第一位：禁用扩展点
    let policy = 1u32;
    // SAFETY：按这一项规定的大小传一个 DWORD。旧系统不支持时返回失败，不用管
    let _ = unsafe {
        SetProcessMitigationPolicy(
            ProcessExtensionPointDisablePolicy,
            (&raw const policy).cast(),
            size_of::<u32>(),
        )
    };
}

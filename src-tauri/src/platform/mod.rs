//! 和操作系统直接打交道的代码：每个平台一份实现，函数名和参数都一样，别处只管调用，不判断平台。
//!
//! 系统没有对应能力时由 `other.rs` 给出替代：没有系统材质就用实色底，读不到键鼠时间就不检测离开，
//! 发不了带按钮的通知就换成普通通知。

#[cfg(windows)]
mod win;
#[cfg(windows)]
pub use win::*;

#[cfg(not(windows))]
mod other;
#[cfg(not(windows))]
pub use other::*;

/// 用户对带按钮的通知做了什么（只有 Windows 能发这种通知）
#[cfg_attr(not(windows), allow(dead_code))]
pub enum Reply<'a> {
    /// 点了哪个按钮（按钮的标识）
    Action(&'a str),
    /// 点了通知本身
    Open,
    /// 关掉了通知
    Dismissed,
}

/// 鼠标在窗口里的位置（物理像素，从窗口左上角算），以及是不是在窗口范围里
pub type CursorAt = ((f64, f64), bool);

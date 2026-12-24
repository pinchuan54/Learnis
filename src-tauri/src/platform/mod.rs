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

/// 一块屏幕：除掉任务栏以后在哪、多大（物理像素），显示缩放是多少（1 是 100%）
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Display {
    pub at: (i32, i32),
    pub size: (i32, i32),
    pub scale: f64,
}

/// 系统菜单里的一项。`text` 为空是分隔线，有 `items` 的是子菜单
#[derive(Debug, Clone, Default)]
pub struct MenuItem {
    pub id: String,
    pub text: String,
    /// 打没打勾；不是开关、单选的项为空
    pub checked: Option<bool>,
    pub items: Vec<MenuItem>,
}

/// 系统接口不成功时，各平台报的错不一样
pub type Fallible<T> = Result<T, Box<dyn std::error::Error>>;

/// 原生悬浮窗收到的动静。位置从窗口左上角算起，物理像素
#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Debug, Clone, Copy)]
pub enum FloatEvent {
    Move([f32; 2]),
    Leave,
    /// 按下左键；`twice` 是双击的第二下
    Down {
        at: [f32; 2],
        twice: bool,
    },
    Up([f32; 2]),
    /// 按着的时候鼠标被别的程序抢走了
    Lost,
    /// 点了右键
    Menu,
    /// 读屏软件点了按钮，没有按下、松手的过程
    Click,
    /// 按住 Ctrl 滚了一格，1 是变大
    Zoom(i64),
    /// 到了显示缩放不同的屏幕上
    Rescaled(f64),
    /// 屏幕、深浅色、减弱动画这些系统设置可能变了
    System,
    /// 睡眠醒来，或者系统的合成器重启过：画面要重新交一遍
    Awake,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cursor {
    Arrow,
    Grabbing,
    /// 左上到右下的双箭头
    Falling,
    /// 左下到右上的双箭头
    Rising,
}

/// 原生悬浮窗整个画面的样子：多不透明，围着 `center` 缩放多少
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Glance {
    pub opacity: f32,
    pub scale: f32,
    pub center: [f32; 2],
}

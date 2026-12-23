//! 原生悬浮窗的窗口。两个叠在一起、一起动：`glass` 放画面，鼠标永远穿过去；`touch` 没有内容，
//! 裁成看得见的形状，只管鼠标，点它不抢焦点。交给系统合成的窗口不按像素判断点没点到，
//! 而按形状裁窗口会把投影一起裁掉，所以分开。
//!
//! 窗口过程只把系统消息换成 [`FloatEvent`] 记下来，由这个线程自己取走：处理到一半时不会又被叫进来。

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::thread;
use std::time::{Duration, Instant};

use windows::System::DispatcherQueueController;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::{CompositionBorderMode, Compositor, ContainerVisual};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::Graphics::Gdi::{
    CombineRgn, CreatePolygonRgn, CreateRoundRectRgn, DeleteObject, RGN_OR, SetWindowRgn, WINDING,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows::Win32::System::SystemServices::MK_CONTROL;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::System::WinRT::{
    CreateDispatcherQueueController, DQTAT_COM_NONE, DQTYPE_THREAD_CURRENT, DispatcherQueueOptions,
};
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent,
};
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, HSTRING, Interface, PCWSTR, Result, w};
use windows_numerics::Vector3;

use super::compose::Stage;
use super::cursor::Fist;
use super::font::WinFonts;
use super::topmost;
use crate::platform::{Cursor, Fallible, FloatEvent, Glance};
use crate::skin::draw::{Piece, Round};
use crate::skin::node::Rect;
use crate::skin::paint::Painter;

/// 隔这么久（秒）看一眼有没有被别的窗口盖住
const TOPMOST: f64 = 0.1;
/// 手指碰出来的鼠标消息，附加信息带着这个记号（微软定的），最后 7 位是别的用处
const TOUCH: u32 = 0xFF51_5780;

thread_local! {
    static EVENTS: RefCell<Vec<FloatEvent>> = const { RefCell::new(Vec::new()) };
    static CURSOR: Cell<Option<HCURSOR>> = const { Cell::new(None) };
}

/// 从别的线程把悬浮窗的线程叫醒
pub struct Waker(isize);

impl Waker {
    pub fn wake(&self) {
        // SAFETY：只发一个空消息；窗口已经没了时接口返回失败
        let _ = unsafe { PostMessageW(Some(HWND(self.0 as _)), WM_NULL, WPARAM(0), LPARAM(0)) };
    }
}

pub struct FloatWindow {
    glass: HWND,
    touch: HWND,
    button: HWND,
    fonts: Rc<WinFonts>,
    painter: Painter,
    screen: Option<Screen>,
    queue: DispatcherQueueController,
    start: Instant,
    checked: f64,
    /// 鼠标能碰到的形状，变了才重新裁
    outline: Vec<i32>,
    /// 给读屏软件看的：窗口叫什么、按钮叫什么、在哪
    names: (String, String, [i32; 4]),
    fist: Option<Fist>,
}

/// 挂在 `glass` 上的画面
struct Screen {
    stage: Stage,
    /// 套在整个画面外面：出现时弹一下，不用时变淡
    whole: ContainerVisual,
    compositor: Compositor,
    _target: DesktopWindowTarget,
}

impl FloatWindow {
    /// 建好窗口，先不显示。之后都要在同一个线程里用
    pub fn new() -> Fallible<Self> {
        // SAFETY：合成器要求线程上有一个消息分发队列
        let queue = unsafe {
            CreateDispatcherQueueController(DispatcherQueueOptions {
                dwSize: size_of::<DispatcherQueueOptions>() as u32,
                threadType: DQTYPE_THREAD_CURRENT,
                apartmentType: DQTAT_COM_NONE,
            })?
        };
        let fonts = Rc::new(WinFonts::new()?);
        let glass = window(
            glass_proc,
            w!("learnis-float"),
            WS_EX_LAYERED | WS_EX_TRANSPARENT,
            None,
        )?;
        let touch = window(
            touch_proc,
            w!("learnis-float-touch"),
            WINDOW_EX_STYLE(0),
            Some(glass),
        )?;
        let button = button(touch)?;
        EVENTS.take();
        CURSOR.take();
        let mut me = Self {
            glass,
            touch,
            button,
            painter: Painter::new(fonts.clone()),
            fonts,
            screen: None,
            queue,
            start: Instant::now(),
            checked: 0.0,
            outline: Vec::new(),
            names: Default::default(),
            fist: None,
        };
        me.renew()?;
        Ok(me)
    }

    /// 画面从头交一遍：刚打开，或者睡眠醒来、系统的合成器重启过
    pub fn renew(&mut self) -> Fallible<()> {
        // 先关掉旧的：一个窗口上只能挂一份
        self.screen = None;
        self.screen = Some(Screen::new(self.glass)?);
        Ok(())
    }

    pub fn fonts(&self) -> Rc<WinFonts> {
        self.fonts.clone()
    }

    pub fn waker(&self) -> Waker {
        Waker(self.touch.0 as isize)
    }

    /// 打开以后过了多少秒
    pub fn now(&self) -> f64 {
        self.start.elapsed().as_secs_f64()
    }

    /// 所在屏幕的显示缩放
    pub fn dpr(&self) -> f64 {
        // SAFETY：只读取自己的窗口
        f64::from(unsafe { GetDpiForWindow(self.glass) }) / 96.0
    }

    fn rect(&self) -> RECT {
        let mut rect = RECT::default();
        // SAFETY：只读取自己的窗口，写进自己的变量
        let _ = unsafe { GetWindowRect(self.glass, &mut rect) };
        rect
    }

    /// 窗口左上角在屏幕的哪里
    pub fn at(&self) -> (f64, f64) {
        let rect = self.rect();
        (f64::from(rect.left), f64::from(rect.top))
    }

    pub fn size(&self) -> (f64, f64) {
        let rect = self.rect();
        (
            f64::from(rect.right - rect.left),
            f64::from(rect.bottom - rect.top),
        )
    }

    /// 等到有动静，或者到了 `until`。已经到了就跟着屏幕刷新走一帧
    pub fn wait(&mut self, until: f64) -> Vec<FloatEvent> {
        let now = self.now();
        let left = until.min(self.checked + TOPMOST) - now;
        // SAFETY：标准的等消息、取消息、派发
        unsafe {
            if until <= now {
                if DwmFlush().is_err() {
                    thread::sleep(Duration::from_millis(8));
                }
            } else if left > 0.0 {
                let ms = (left * 1000.0).ceil() as u32;
                MsgWaitForMultipleObjects(None, false, ms, QS_ALLINPUT);
            }
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&msg);
            }
        }
        if self.now() >= self.checked + TOPMOST {
            topmost::keep(&[self.glass, self.touch]);
            self.checked = self.now();
        }
        EVENTS.take()
    }

    /// 两个窗口一次摆好
    pub fn put(&self, (x, y): (i32, i32), (w, h): (i32, i32)) {
        let flags = SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_NOACTIVATE;
        // SAFETY：都是自己的窗口
        let _ = unsafe {
            BeginDeferWindowPos(2)
                .and_then(|both| DeferWindowPos(both, self.glass, None, x, y, w, h, flags))
                .and_then(|both| DeferWindowPos(both, self.touch, None, x, y, w, h, flags))
                .and_then(|both| EndDeferWindowPos(both))
        };
    }

    pub fn show(&self) {
        for window in [self.glass, self.touch] {
            // SAFETY：都是自己的窗口
            let _ = unsafe { ShowWindow(window, SW_SHOWNOACTIVATE) };
        }
    }

    /// 鼠标能碰到的只有 `body` 和多边形 `corner`，别处的点击落到下面的软件
    pub fn touchable(&mut self, body: &Round, corner: &[[f32; 2]]) {
        let (r, [rx, ry]) = (body.rect, body.radii[0]);
        let whole = |v: f32| v.round() as i32;
        // 右边、下边那一条不算在内
        let mut outline: Vec<i32> = [
            r.x,
            r.y,
            r.right() + 1.0,
            r.bottom() + 1.0,
            rx * 2.0,
            ry * 2.0,
        ]
        .map(whole)
        .into();
        outline.extend(corner.iter().flatten().map(|v| whole(*v)));
        if outline == self.outline {
            return;
        }
        // SAFETY：区域交给窗口后归系统管，另一个用完就删
        unsafe {
            let [left, top, right, bottom, w, h] = outline[..6].try_into().expect("六个数");
            let region = CreateRoundRectRgn(left, top, right, bottom, w, h);
            let points: Vec<POINT> = outline[6..]
                .chunks(2)
                .map(|at| POINT { x: at[0], y: at[1] })
                .collect();
            if !points.is_empty() {
                let extra = CreatePolygonRgn(&points, WINDING);
                CombineRgn(Some(region), Some(region), Some(extra), RGN_OR);
                let _ = DeleteObject(extra.into());
            }
            SetWindowRgn(self.touch, Some(region), false);
        }
        self.outline = outline;
    }

    /// 换成新的画面。和上次一样的那几块不动，接着播
    pub fn draw(&mut self, pieces: Vec<Piece>, glance: Glance, now: f64) -> Fallible<()> {
        let (w, h) = self.size();
        let window = Rect {
            x: 0.0,
            y: 0.0,
            w: w as f32,
            h: h as f32,
        };
        let screen = self.screen.as_mut().ok_or("画面没建起来")?;
        screen.stage.show(pieces, &self.painter, window, now)?;
        let [x, y] = glance.center;
        let whole = &screen.whole;
        whole.SetCenterPoint(Vector3 { X: x, Y: y, Z: 0.0 })?;
        whole.SetScale(Vector3 {
            X: glance.scale,
            Y: glance.scale,
            Z: 1.0,
        })?;
        Ok(whole.SetOpacity(glance.opacity.clamp(0.0, 1.0))?)
    }

    /// 给读屏软件看的：表上显示什么，按钮叫什么、在哪
    pub fn describe(&mut self, time: &str, name: &str, at: Rect) {
        let at = [at.x, at.y, at.w, at.h].map(|v| v.round() as i32);
        if (time, name, at) == (&self.names.0, &self.names.1, self.names.2) {
            return;
        }
        self.names = (time.into(), name.into(), at);
        let [x, y, w, h] = at;
        // SAFETY：都是自己的窗口
        unsafe {
            let _ = SetWindowTextW(self.touch, &HSTRING::from(format!("Learnis 悬浮窗 {time}")));
            let _ = SetWindowTextW(self.button, &HSTRING::from(name));
            let _ = SetWindowPos(self.button, None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
        }
    }

    /// 鼠标停在上面时的样子
    pub fn cursor(&mut self, cursor: Cursor) {
        // SAFETY：只取系统自带的光标，不用释放
        let system = |name| unsafe { LoadCursorW(None, name) }.ok();
        let shape = match cursor {
            Cursor::Arrow => system(IDC_ARROW),
            Cursor::Falling => system(IDC_SIZENWSE),
            Cursor::Rising => system(IDC_SIZENESW),
            Cursor::Grabbing => {
                let dpr = self.dpr() as f32;
                let fist = match self.fist.take() {
                    None => Fist::new(&self.painter, dpr).ok(),
                    fist => fist,
                };
                self.fist = fist;
                self.fist.as_ref().map(|fist| fist.0)
            }
        };
        if CURSOR.replace(shape) != shape {
            set_cursor();
        }
        // 不用了就扔掉：下次拖动可能在缩放不同的屏幕上
        if cursor != Cursor::Grabbing {
            self.fist = None;
        }
    }
}

impl Drop for FloatWindow {
    fn drop(&mut self) {
        self.screen = None;
        // SAFETY：都是自己的窗口。分发队列要收拾完才能让线程结束，最多等十分之一秒
        unsafe {
            let _ = DestroyWindow(self.touch);
            let _ = DestroyWindow(self.glass);
            if let Ok(closing) = self.queue.ShutdownQueueAsync() {
                let start = Instant::now();
                while closing.Status().is_ok_and(|status| status.0 == 0)
                    && start.elapsed() < Duration::from_millis(100)
                {
                    MsgWaitForMultipleObjects(None, false, 10, QS_ALLINPUT);
                    let mut msg = MSG::default();
                    while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                        DispatchMessageW(&msg);
                    }
                }
            }
        }
    }
}

impl Screen {
    fn new(window: HWND) -> Result<Self> {
        let compositor = Compositor::new()?;
        let stage = Stage::new(compositor.clone())?;
        let whole = compositor.CreateContainerVisual()?;
        whole.SetBorderMode(CompositionBorderMode::Soft)?;
        whole.Children()?.InsertAtTop(&stage.root)?;
        let desktop: ICompositorDesktopInterop = compositor.cast()?;
        // SAFETY：窗口是自己的，比画面活得久
        let target = unsafe { desktop.CreateDesktopWindowTarget(window, false)? };
        target.SetRoot(&whole)?;
        Ok(Self {
            stage,
            whole,
            compositor,
            _target: target,
        })
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        let _ = self.compositor.Close();
    }
}

type Proc = unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT;

/// 建一个窗口：没有边框、置顶、不进任务栏、点它不抢焦点，画面不经过窗口自己那一份
fn window(proc: Proc, class: PCWSTR, style: WINDOW_EX_STYLE, owner: Option<HWND>) -> Result<HWND> {
    let base = WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP;
    // SAFETY：常规的注册窗口类、建窗口，类名是静态字符串。第二次注册会失败，不用管
    unsafe {
        let instance = GetModuleHandleW(None)?.into();
        RegisterClassW(&WNDCLASSW {
            style: CS_DBLCLKS,
            lpfnWndProc: Some(proc),
            hInstance: instance,
            lpszClassName: class,
            ..Default::default()
        });
        CreateWindowExW(
            base | style,
            class,
            w!("Learnis 悬浮窗"),
            WS_POPUP,
            0,
            0,
            1,
            1,
            owner,
            None,
            Some(instance),
            None,
        )
    }
}

/// 给读屏软件用的按钮：系统自带的控件，读屏认得、能点。看不见，鼠标也点不到它
fn button(parent: HWND) -> Result<HWND> {
    // SAFETY：常规的建控件，跟着父窗口一起销毁
    unsafe {
        let button = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("BUTTON"),
            None,
            WS_CHILD | WS_VISIBLE,
            0,
            0,
            0,
            0,
            Some(parent),
            None,
            None,
            None,
        )?;
        let _ = SetWindowSubclass(button, Some(button_proc), 0, 0);
        Ok(button)
    }
}

unsafe extern "system" fn button_proc(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    if msg == WM_NCHITTEST {
        return LRESULT(HTTRANSPARENT as isize);
    }
    // SAFETY：参数原样转交
    unsafe { DefSubclassProc(hwnd, msg, wp, lp) }
}

/// 放画面的窗口什么都不管
unsafe extern "system" fn glass_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // SAFETY：参数原样转交
    unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
}

unsafe extern "system" fn touch_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let at = || {
        let part = |shift: u32| f32::from((lp.0 >> shift) as i16);
        [part(0), part(16)]
    };
    let event = match msg {
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_SETCURSOR => {
            set_cursor();
            return LRESULT(1);
        }
        WM_MOUSEMOVE => {
            let mut track = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: hwnd,
                dwHoverTime: 0,
            };
            // SAFETY：离开时要一个消息
            let _ = unsafe { TrackMouseEvent(&mut track) };
            FloatEvent::Move(at())
        }
        WM_MOUSELEAVE => FloatEvent::Leave,
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            // SAFETY：移出窗口也要收到鼠标
            unsafe { SetCapture(hwnd) };
            FloatEvent::Down {
                at: at(),
                twice: msg == WM_LBUTTONDBLCLK,
            }
        }
        WM_LBUTTONUP => {
            push(FloatEvent::Up(at()));
            // 手指抬起后没有「离开」，自己补一个，不然一直展开着
            // SAFETY：只读取这条消息的附加信息
            if unsafe { GetMessageExtraInfo() }.0 as u32 & !0x7F == TOUCH {
                push(FloatEvent::Leave);
            }
            // SAFETY：放掉自己捕获的鼠标，会再收到一个 WM_CAPTURECHANGED
            let _ = unsafe { ReleaseCapture() };
            return LRESULT(0);
        }
        WM_CAPTURECHANGED => FloatEvent::Lost,
        WM_RBUTTONUP => FloatEvent::Menu,
        // 通知码在高 16 位，BN_CLICKED 是 0
        WM_COMMAND if wp.0 >> 16 == 0 => FloatEvent::Click,
        WM_MOUSEWHEEL if wp.0 as u32 & MK_CONTROL.0 != 0 => {
            FloatEvent::Zoom(if (wp.0 >> 16) as i16 > 0 { 1 } else { -1 })
        }
        WM_DPICHANGED => FloatEvent::Rescaled(f64::from(wp.0 as u16) / 96.0),
        WM_DISPLAYCHANGE | WM_SETTINGCHANGE => FloatEvent::System,
        WM_DWMCOMPOSITIONCHANGED => FloatEvent::Awake,
        WM_POWERBROADCAST if wp.0 as u32 == PBT_APMRESUMEAUTOMATIC => FloatEvent::Awake,
        // SAFETY：参数原样转交
        _ => return unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    };
    push(event);
    LRESULT(0)
}

fn push(event: FloatEvent) {
    EVENTS.with_borrow_mut(|events| events.push(event));
}

fn set_cursor() {
    // SAFETY：光标是系统自带的，或者窗口还留着的
    unsafe { SetCursor(CURSOR.get()) };
}

/// 鼠标在屏幕的哪里
pub fn mouse() -> Option<(f64, f64)> {
    let mut at = POINT::default();
    // SAFETY：写进自己的变量
    unsafe { GetCursorPos(&mut at) }.ok()?;
    Some((f64::from(at.x), f64::from(at.y)))
}

/// 系统里软件用深色还是浅色
pub fn dark() -> bool {
    let mut light = 1u32;
    let mut size = size_of::<u32>() as u32;
    // SAFETY：按 DWORD 读进自己的变量；没有这一项就是浅色
    let _ = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut light).cast()),
            Some(&mut size),
        )
    };
    light == 0
}

/// 系统设了减弱动画
pub fn calm() -> bool {
    let mut moving = BOOL(1);
    // SAFETY：按 BOOL 读进自己的变量
    let _ = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some((&raw mut moving).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    !moving.as_bool()
}

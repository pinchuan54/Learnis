//! 拖动时的握拳光标。系统没有自带的，画一个。

use windows::Win32::Graphics::Gdi::{
    BITMAPINFO, BITMAPINFOHEADER, CreateBitmap, CreateDIBSection, DIB_RGB_COLORS, DeleteObject,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateIconIndirect, DestroyCursor, HCURSOR, ICONINFO,
};
use windows::core::Result;

use crate::skin::draw::{Draw, Fill, Round};
use crate::skin::node::Rect;
use crate::skin::paint::{Canvas, Painter};

/// 100% 缩放时光标的边长，热点在正中
const SIDE: f32 = 32.0;

/// 用完自己释放
pub struct Fist(pub HCURSOR);

impl Fist {
    pub fn new(painter: &Painter, dpr: f32) -> Result<Self> {
        let side = (SIDE * dpr).round();
        let mut canvas = Canvas::new(Rect {
            x: 0.0,
            y: 0.0,
            w: side,
            h: side,
        });
        painter.all(&draws(dpr), &mut canvas);
        icon(&canvas.bytes(), side as i32).map(Self)
    }
}

impl Drop for Fist {
    fn drop(&mut self) {
        // SAFETY：自己建的光标，窗口关掉时已经不用了
        let _ = unsafe { DestroyCursor(self.0) };
    }
}

/// 四根手指、手掌、拇指，白底黑边，指缝三条线
fn draws(k: f32) -> Vec<Draw> {
    let round = |x: f32, y: f32, w: f32, h: f32, top: f32, bottom: f32| Round {
        rect: Rect {
            x: x * k,
            y: y * k,
            w: w * k,
            h: h * k,
        },
        radii: [top, top, bottom, bottom].map(|r| [r * k; 2]),
    };
    let flat = |v: f32| Fill::Flat([v, v, v, 1.0]);
    // 先画大一圈的黑的，再盖上白的，剩下的就是黑边
    let hand = |by: f32, color: f32| {
        [
            (10.0, 11.0, 3.1, 8.0, 1.5, 0.0),
            (13.1, 10.2, 3.1, 8.0, 1.5, 0.0),
            (16.2, 10.5, 3.0, 8.0, 1.5, 0.0),
            (19.2, 11.6, 2.8, 8.0, 1.4, 0.0),
            (10.0, 14.0, 12.0, 8.0, 0.0, 4.0),
            (8.0, 14.0, 4.0, 4.6, 1.8, 1.8),
        ]
        .map(|(x, y, w, h, top, bottom)| {
            let (w, h) = (w + by * 2.0, h + by * 2.0);
            let part = round(x - by, y - by, w, h, top + by, bottom + by);
            Draw::Box(part, flat(color))
        })
    };
    let gaps = [12.7, 15.8, 18.8];
    let gaps = gaps.map(|x| Draw::Box(round(x, 12.0, 0.8, 3.4, 0.4, 0.4), flat(0.0)));
    [&hand(1.0, 0.0)[..], &hand(0.0, 1.0), &gaps].concat()
}

/// `bytes` 是预乘过的 BGRA，从上到下
fn icon(bytes: &[u8], side: i32) -> Result<HCURSOR> {
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: side,
            // 负的是从上往下存
            biHeight: -side,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    };
    // SAFETY：位图的大小和 bytes 一致；两张位图建好光标后就删，光标里存的是另一份
    unsafe {
        let mut bits = std::ptr::null_mut();
        let color = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), bits.cast(), bytes.len());
        let mask = CreateBitmap(side, side, 1, 1, None);
        let cursor = CreateIconIndirect(&ICONINFO {
            fIcon: false.into(),
            xHotspot: side as u32 / 2,
            yHotspot: side as u32 / 2,
            hbmMask: mask,
            hbmColor: color,
        });
        let _ = DeleteObject(color.into());
        let _ = DeleteObject(mask.into());
        Ok(HCURSOR(cursor?.0))
    }
}

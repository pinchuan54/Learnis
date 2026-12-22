//! 字形：用 DirectWrite 光栅化成灰度，参数和 Chromium 一样，画出来和网页看不出差别。

use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::c_void;
use std::mem::ManuallyDrop;
use std::rc::Rc;

use windows::Win32::Graphics::DirectWrite::*;
use windows::core::{BOOL, HSTRING, IUnknown, Interface, Ref, Result, implement, w};

use crate::skin::format::Family;
use crate::skin::{Face, Fonts, Glyph};

/// 量字、取字形时用的字号，别的字号按比例算
const EM: f32 = 100.0;

/// 哪个字体的第几个字形，字号是 `EM` 时多宽
type Run = (IDWriteFontFace, u16, f32);
type Key = (Family, u16, bool, char);

pub struct WinFonts {
    factory: IDWriteFactory2,
    runs: RefCell<HashMap<Key, Run>>,
    glyphs: RefCell<HashMap<(Key, u32, u8), Rc<Glyph>>>,
}

#[implement(IDWriteTextRenderer)]
struct Capture(RefCell<Option<Run>>);

impl IDWritePixelSnapping_Impl for Capture_Impl {
    fn IsPixelSnappingDisabled(&self, _: *const c_void) -> Result<BOOL> {
        Ok(true.into())
    }
    fn GetCurrentTransform(&self, _: *const c_void, m: *mut DWRITE_MATRIX) -> Result<()> {
        // SAFETY：DirectWrite 传进来的有效输出指针
        unsafe {
            *m = DWRITE_MATRIX {
                m11: 1.0,
                m22: 1.0,
                ..Default::default()
            }
        };
        Ok(())
    }
    fn GetPixelsPerDip(&self, _: *const c_void) -> Result<f32> {
        Ok(1.0)
    }
}

impl IDWriteTextRenderer_Impl for Capture_Impl {
    fn DrawGlyphRun(
        &self,
        _: *const c_void,
        _: f32,
        _: f32,
        _: DWRITE_MEASURING_MODE,
        run: *const DWRITE_GLYPH_RUN,
        _: *const DWRITE_GLYPH_RUN_DESCRIPTION,
        _: Ref<IUnknown>,
    ) -> Result<()> {
        // SAFETY：回调期间 run 和里面的数组有效；只有一个字，取第 0 个
        unsafe {
            let run = &*run;
            let face = run.fontFace.as_ref().expect("字体").clone();
            *self.0.borrow_mut() = Some((face, *run.glyphIndices, *run.glyphAdvances));
        }
        Ok(())
    }
    fn DrawUnderline(
        &self,
        _: *const c_void,
        _: f32,
        _: f32,
        _: *const DWRITE_UNDERLINE,
        _: Ref<IUnknown>,
    ) -> Result<()> {
        Ok(())
    }
    fn DrawStrikethrough(
        &self,
        _: *const c_void,
        _: f32,
        _: f32,
        _: *const DWRITE_STRIKETHROUGH,
        _: Ref<IUnknown>,
    ) -> Result<()> {
        Ok(())
    }
    fn DrawInlineObject(
        &self,
        _: *const c_void,
        _: f32,
        _: f32,
        _: Ref<IDWriteInlineObject>,
        _: BOOL,
        _: BOOL,
        _: Ref<IUnknown>,
    ) -> Result<()> {
        Ok(())
    }
}

fn key(face: &Face, ch: char) -> Key {
    (face.family, face.weight, face.tabular, ch)
}

impl WinFonts {
    pub fn new() -> Result<Self> {
        // SAFETY：常规的建工厂
        let factory = unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)? };
        Ok(Self {
            factory,
            runs: RefCell::default(),
            glyphs: RefCell::default(),
        })
    }

    /// 字体里没有的字由系统换一种字体
    fn load(&self, face: &Face, ch: char) -> Result<Run> {
        let family = match face.family {
            Family::Display => w!("Segoe UI Variable Display"),
            Family::Body => w!("Segoe UI Variable Text"),
        };
        let text: Vec<u16> = ch.encode_utf16(&mut [0; 2]).to_vec();
        // SAFETY：都是 DirectWrite 的常规调用，字符串和数组在调用期间有效
        unsafe {
            let format = self.factory.CreateTextFormat(
                family,
                None,
                DWRITE_FONT_WEIGHT(i32::from(face.weight)),
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                EM,
                &HSTRING::from("zh-CN"),
            )?;
            let layout = self
                .factory
                .CreateTextLayout(&text, &format, 1000.0, 1000.0)?;
            if face.tabular {
                let tabular = self.factory.CreateTypography()?;
                tabular.AddFontFeature(DWRITE_FONT_FEATURE {
                    nameTag: DWRITE_FONT_FEATURE_TAG_TABULAR_FIGURES,
                    parameter: 1,
                })?;
                layout.SetTypography(
                    &tabular,
                    DWRITE_TEXT_RANGE {
                        startPosition: 0,
                        length: text.len() as u32,
                    },
                )?;
            }
            let capture: IDWriteTextRenderer = Capture(RefCell::new(None)).into();
            layout.Draw(None, &capture, 0.0, 0.0)?;
            let run = capture.cast_object_ref::<Capture>()?.0.borrow_mut().take();
            Ok(run.expect("每个字都有字形"))
        }
    }

    fn run(&self, face: &Face, ch: char) -> Run {
        let load = || self.load(face, ch).expect("读取字体");
        self.runs
            .borrow_mut()
            .entry(key(face, ch))
            .or_insert_with(load)
            .clone()
    }

    /// 用三倍横向采样的贴图取平均
    fn raster(&self, face: &Face, ch: char, x: f32) -> Result<Glyph> {
        let (font, index, advance) = self.run(face, ch);
        let advance = advance * face.size / EM;
        let run = DWRITE_GLYPH_RUN {
            fontFace: ManuallyDrop::new(Some(font)),
            fontEmSize: face.size,
            glyphCount: 1,
            glyphIndices: &index,
            glyphAdvances: &advance,
            ..Default::default()
        };
        // SAFETY：run 引用的数据活到调用结束；输出缓冲按 GetAlphaTextureBounds 给的大小分配
        let glyph = unsafe {
            let analysis = self.factory.CreateGlyphRunAnalysis(
                &run,
                None,
                DWRITE_RENDERING_MODE_NATURAL_SYMMETRIC,
                DWRITE_MEASURING_MODE_NATURAL,
                DWRITE_GRID_FIT_MODE_ENABLED,
                DWRITE_TEXT_ANTIALIAS_MODE_CLEARTYPE,
                x,
                0.0,
            )?;
            let bounds = analysis.GetAlphaTextureBounds(DWRITE_TEXTURE_CLEARTYPE_3x1)?;
            let w = (bounds.right - bounds.left).max(0) as usize;
            let h = (bounds.bottom - bounds.top).max(0) as usize;
            let mut rgb = vec![0; w * h * 3];
            if !rgb.is_empty() {
                analysis.CreateAlphaTexture(DWRITE_TEXTURE_CLEARTYPE_3x1, &bounds, &mut rgb)?;
            }
            let a = rgb
                .chunks(3)
                .map(|c| (c.iter().map(|&v| u16::from(v)).sum::<u16>() / 3) as u8)
                .collect();
            Glyph {
                x: bounds.left,
                y: bounds.top,
                w,
                h,
                a,
            }
        };
        drop(ManuallyDrop::into_inner(run.fontFace));
        Ok(glyph)
    }
}

impl Fonts for WinFonts {
    fn advance(&self, face: &Face, ch: char) -> f32 {
        self.run(face, ch).2 * face.size / EM
    }

    fn rise(&self, face: &Face) -> (f32, f32) {
        let mut m = DWRITE_FONT_METRICS::default();
        // SAFETY：写进自己的变量
        unsafe { self.run(face, '0').0.GetMetrics(&mut m) };
        let px = face.size / f32::from(m.designUnitsPerEm);
        (
            (f32::from(m.ascent) * px).round(),
            (f32::from(m.descent) * px).round(),
        )
    }

    fn contrast(&self) -> f32 {
        // SAFETY：常规调用
        let params = unsafe { self.factory.CreateRenderingParams() };
        params
            .and_then(|params| params.cast::<IDWriteRenderingParams1>())
            .map_or(1.0, |params| {
                // SAFETY：同上
                unsafe { params.GetGrayscaleEnhancedContrast() }
            })
    }

    fn glyph(&self, face: &Face, ch: char, quarter: u8) -> Rc<Glyph> {
        let mut glyphs = self.glyphs.borrow_mut();
        let key = (key(face, ch), face.size.to_bits(), quarter);
        // 放大途中每一帧字号都不一样，攒多了就从头来
        if glyphs.len() > 300 && !glyphs.contains_key(&key) {
            glyphs.clear();
        }
        let draw = || {
            Rc::new(
                self.raster(face, ch, f32::from(quarter) / 4.0)
                    .expect("画字"),
            )
        };
        glyphs.entry(key).or_insert_with(draw).clone()
    }
}

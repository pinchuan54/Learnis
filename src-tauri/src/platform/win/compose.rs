//! 把画面交给系统合成器：一张图一个图层，在动的由系统自己播，这边不用每帧醒来。

use std::time::Duration;

use windows::Foundation::TimeSpan;
use windows::Graphics::DirectX::{DirectXAlphaMode, DirectXPixelFormat};
use windows::Graphics::SizeInt32;
use windows::UI::Composition::*;
use windows::Win32::Foundation::{HMODULE, POINT};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_WARP;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::System::WinRT::Composition::*;
use windows::core::{HSTRING, Interface, Result, h};
use windows_numerics::{Matrix4x4, Vector2, Vector3};

use crate::skin::draw::{Draw, Fill, Group, Piece, Round};
use crate::skin::motion::{Curve, Motion, What};
use crate::skin::node::Rect;
use crate::skin::paint::{Canvas, Painter};

pub struct Stage {
    compositor: Compositor,
    graphics: CompositionGraphicsDevice,
    context: ID3D11DeviceContext,
    /// 所有画面都挂在它下面；挂到窗口上、整体缩放和变淡由外面做
    pub root: ContainerVisual,
    shown: Vec<(Piece, Visual)>,
    /// 停住，动作都停在给定的时刻（对图用）
    pub frozen: bool,
}

fn v2(x: f32, y: f32) -> Vector2 {
    Vector2 { X: x, Y: y }
}
fn v3(x: f32, y: f32) -> Vector3 {
    Vector3 { X: x, Y: y, Z: 0.0 }
}

impl Stage {
    pub fn new(compositor: Compositor) -> Result<Self> {
        let (mut device, mut context) = (None, None);
        // SAFETY：常规的建设备
        let graphics = unsafe {
            // 只用来把像素传给系统，软件设备就够了；显卡设备要加载驱动，多占四十多 MB
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_WARP,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )?;
            let interop: ICompositorInterop = compositor.cast()?;
            interop.CreateGraphicsDevice(&device.expect("设备"))?
        };
        let root = compositor.CreateContainerVisual()?;
        // 转动、缩放时边缘要抗锯齿
        root.SetBorderMode(CompositionBorderMode::Soft)?;
        Ok(Self {
            compositor,
            graphics,
            context: context.expect("设备"),
            root,
            shown: Vec::new(),
            frozen: false,
        })
    }

    /// 换成新的画面。和原来一样的那几块不动，接着播
    pub fn show(
        &mut self,
        pieces: Vec<Piece>,
        painter: &Painter,
        window: Rect,
        now: f64,
    ) -> Result<()> {
        let mut old: Vec<Option<(Piece, Visual)>> = std::mem::take(&mut self.shown)
            .into_iter()
            .map(Some)
            .collect();
        let children = self.root.Children()?;
        let mut below: Option<Visual> = None;
        for piece in pieces {
            let same = old
                .iter_mut()
                .find(|slot| slot.as_ref().is_some_and(|(known, _)| *known == piece));
            let visual = match same.and_then(Option::take) {
                Some((_, visual)) => visual,
                None => {
                    let visual = self.build(&piece, painter, window, now)?;
                    match &below {
                        Some(below) => children.InsertAbove(&visual, below)?,
                        None => children.InsertAtBottom(&visual)?,
                    }
                    visual
                }
            };
            below = Some(visual.clone());
            self.shown.push((piece, visual));
        }
        for (_, visual) in old.into_iter().flatten() {
            children.Remove(&visual)?;
        }
        Ok(())
    }

    fn build(&self, piece: &Piece, painter: &Painter, window: Rect, now: f64) -> Result<Visual> {
        let (group, kids) = match piece {
            Piece::Picture(draws) => return self.picture(&painter.picture(draws, window))?.cast(),
            Piece::Moving { group, kids } => (group, kids),
        };
        let inner = self.compositor.CreateContainerVisual()?;
        let mut children = inner.Children()?;
        if group.zoom != 1.0 {
            let small = self.compositor.CreateContainerVisual()?;
            let back = 1.0 / group.zoom;
            small.SetScale(Vector3 {
                X: back,
                Y: back,
                Z: 1.0,
            })?;
            children.InsertAtTop(&small)?;
            children = small.Children()?;
        }
        for kid in kids {
            // 在动的里面可能有一截在窗口外面，过一会儿才露出来
            let all = window.grow(window.w * 4.0);
            children.InsertAtTop(&self.build(kid, painter, all, now)?)?;
        }
        let [x, y] = group.center;
        inner.SetCenterPoint(v3(x, y))?;
        inner.SetOpacity(group.opacity)?;
        for motion in &group.motions {
            self.play(&inner, motion, now)?;
        }
        let mut outer: Visual = inner.cast()?;
        if group.depth > 0.0 {
            // 从 depth 远的地方正对着中心看过来
            let mut view = Matrix4x4::translation(0.0, 0.0, 0.0);
            view.M34 = -1.0 / group.depth;
            let stage = self.compositor.CreateContainerVisual()?;
            stage.SetTransformMatrix(
                Matrix4x4::translation(-x, -y, 0.0) * view * Matrix4x4::translation(x, y, 0.0),
            )?;
            stage.Children()?.InsertAtTop(&outer)?;
            outer = stage.cast()?;
        }
        if group.masks.is_empty() {
            Ok(outer)
        } else {
            self.masked(&outer, group, painter, window)
        }
    }

    /// 在动的东西上面盖一张不动的遮罩：先当成一张图，再按遮罩露出来
    fn masked(
        &self,
        inside: &Visual,
        group: &Group,
        painter: &Painter,
        window: Rect,
    ) -> Result<Visual> {
        // 遮罩就是一块涂满的方框，按同样的裁剪、渐隐画出来
        let mask = painter.picture(&[cover(group, window)], window);
        let area = mask.area();
        let holder = self.compositor.CreateContainerVisual()?;
        holder.SetBorderMode(CompositionBorderMode::Soft)?;
        holder.Children()?.InsertAtTop(inside)?;
        let live = self.compositor.CreateVisualSurface()?;
        live.SetSourceVisual(&holder)?;
        live.SetSourceOffset(v2(area.x, area.y))?;
        live.SetSourceSize(v2(area.w, area.h))?;
        let brush = self.compositor.CreateMaskBrush()?;
        brush.SetSource(&self.brush(&live.cast()?)?)?;
        brush.SetMask(&self.brush(&self.upload(&mask)?)?)?;
        let sprite = self.sprite(area)?;
        sprite.SetBrush(&brush)?;
        sprite.cast()
    }

    /// 一个属性一个动画，从现在走到的地方接着播
    fn play(&self, visual: &ContainerVisual, motion: &Motion, now: f64) -> Result<()> {
        let names: &[HSTRING] = match motion.what {
            What::X => &[h!("Offset.X").clone()],
            What::Y => &[h!("Offset.Y").clone()],
            What::Scale => &[h!("Scale.X").clone(), h!("Scale.Y").clone()],
            What::ScaleX => &[h!("Scale.X").clone()],
            What::Opacity => &[h!("Opacity").clone()],
            What::Rotate => &[h!("RotationAngleInDegrees").clone()],
            What::Turn => {
                visual.SetRotationAxis(Vector3 {
                    X: 1.0,
                    Y: 0.0,
                    Z: 0.0,
                })?;
                visual.SetBackfaceVisibility(CompositionBackfaceVisibility::Hidden)?;
                &[h!("RotationAngleInDegrees").clone()]
            }
        };
        let frames = self.compositor.CreateScalarKeyFrameAnimation()?;
        let mut last = -1.0;
        for &(at, value, curve) in &motion.keys {
            // 同一时刻的两个值是突然跳变，错开一点点才能都留下
            let at = if at <= last { last + 1e-4 } else { at };
            last = at;
            frames.InsertKeyFrameWithEasingFunction(at.min(1.0), value, &self.ease(curve)?)?;
        }
        frames.SetDuration(TimeSpan::from(Duration::from_secs_f64(motion.seconds)))?;
        if motion.forever {
            frames.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
        }
        for name in names {
            visual.StartAnimation(name, &frames)?;
            let phase = motion.phase(now);
            if phase > 0.0 || self.frozen {
                let clock = visual.TryGetAnimationController(name)?;
                clock.Pause()?;
                clock.SetProgress(phase)?;
                if !self.frozen {
                    clock.Resume()?;
                }
            }
        }
        Ok(())
    }

    fn ease(&self, curve: Curve) -> Result<CompositionEasingFunction> {
        if curve == Curve::LINEAR {
            return self.compositor.CreateLinearEasingFunction()?.cast();
        }
        let [x1, y1, x2, y2] = curve.0;
        self.compositor
            .CreateCubicBezierEasingFunction(v2(x1, y1), v2(x2, y2))?
            .cast()
    }

    fn sprite(&self, area: Rect) -> Result<SpriteVisual> {
        let sprite = self.compositor.CreateSpriteVisual()?;
        sprite.SetOffset(v3(area.x, area.y))?;
        sprite.SetSize(v2(area.w, area.h))?;
        Ok(sprite)
    }

    fn picture(&self, canvas: &Canvas) -> Result<SpriteVisual> {
        let sprite = self.sprite(canvas.area())?;
        if canvas.w * canvas.h > 0 {
            sprite.SetBrush(&self.brush(&self.upload(canvas)?)?)?;
        }
        Ok(sprite)
    }

    /// 左上角对着图层的左上角，不缩放
    fn brush(&self, surface: &ICompositionSurface) -> Result<CompositionSurfaceBrush> {
        let brush = self.compositor.CreateSurfaceBrushWithSurface(surface)?;
        brush.SetStretch(CompositionStretch::None)?;
        brush.SetHorizontalAlignmentRatio(0.0)?;
        brush.SetVerticalAlignmentRatio(0.0)?;
        Ok(brush)
    }

    fn upload(&self, canvas: &Canvas) -> Result<ICompositionSurface> {
        let (w, h) = (canvas.w.max(1), canvas.h.max(1));
        let surface = self.graphics.CreateDrawingSurface2(
            SizeInt32 {
                Width: w as i32,
                Height: h as i32,
            },
            DirectXPixelFormat::B8G8R8A8UIntNormalized,
            DirectXAlphaMode::Premultiplied,
        )?;
        let bytes = canvas.bytes();
        let target: ICompositionDrawingSurfaceInterop = surface.cast()?;
        let mut at = POINT::default();
        // SAFETY：只写系统给的那一块，大小和 bytes 一致
        unsafe {
            let texture: ID3D11Texture2D = target.BeginDraw(None, &mut at)?;
            let (left, top) = (at.x as u32, at.y as u32);
            let block = D3D11_BOX {
                left,
                top,
                front: 0,
                right: left + w as u32,
                bottom: top + h as u32,
                back: 1,
            };
            if !bytes.is_empty() {
                self.context.UpdateSubresource(
                    &texture,
                    0,
                    Some(&block),
                    bytes.as_ptr().cast(),
                    w as u32 * 4,
                    0,
                );
            }
            target.EndDraw()?;
        }
        surface.cast()
    }
}

fn cover(group: &Group, window: Rect) -> Draw {
    let whole = Draw::Box(
        Round {
            rect: window,
            radii: [[0.0; 2]; 4],
        },
        Fill::Flat([1.0; 4]),
    );
    Draw::Group(Group {
        masks: group.masks.clone(),
        kids: vec![whole],
        ..Group::default()
    })
}

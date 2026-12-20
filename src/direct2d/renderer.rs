//! Painting with Direct2D, and taking it to a transparent window through
//! DirectComposition.

use std::mem::ManuallyDrop;
use std::sync::Arc;

use gpui_kit::{Pixels, Point, Rgba};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HMODULE, HWND};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_F, D2D_SIZE_F, D2D_SIZE_U, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F,
    D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_END, D2D1_FIGURE_END_CLOSED, D2D1_FIGURE_END_OPEN,
    D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ARC_SEGMENT, D2D1_ARC_SIZE_SMALL, D2D1_BITMAP_OPTIONS, D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
    D2D1_BITMAP_OPTIONS_TARGET, D2D1_BITMAP_PROPERTIES1, D2D1_CAP_STYLE_ROUND,
    D2D1_DASH_STYLE_CUSTOM, D2D1_DASH_STYLE_SOLID, D2D1_DEVICE_CONTEXT_OPTIONS_NONE,
    D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT, D2D1_FACTORY_TYPE_SINGLE_THREADED,
    D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR, D2D1_LINE_JOIN_ROUND, D2D1_QUADRATIC_BEZIER_SEGMENT,
    D2D1_STROKE_STYLE_PROPERTIES1, D2D1_STROKE_TRANSFORM_TYPE_NORMAL,
    D2D1_SWEEP_DIRECTION_CLOCKWISE, D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE, D2D1CreateFactory,
    ID2D1Bitmap1, ID2D1DeviceContext, ID2D1Factory1, ID2D1GeometrySink, ID2D1PathGeometry1,
    ID2D1SolidColorBrush, ID2D1StrokeStyle1,
};
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE, D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION, D3D11CreateDevice, ID3D11Device,
};
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice, IDCompositionDevice, IDCompositionTarget, IDCompositionVisual,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
    DWRITE_FONT_WEIGHT_NORMAL, DWRITE_LINE_SPACING_METHOD_UNIFORM, DWRITE_MEASURING_MODE_NATURAL,
    DWRITE_WORD_WRAPPING_NO_WRAP, DWriteCreateFactory, IDWriteFactory,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory2, DXGI_CREATE_FACTORY_FLAGS, DXGI_PRESENT, DXGI_SWAP_CHAIN_DESC1,
    DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT, DXGI_SWAP_EFFECT_FLIP_DISCARD,
    DXGI_USAGE_RENDER_TARGET_OUTPUT, IDXGIDevice, IDXGIFactory2, IDXGISurface, IDXGISwapChain2,
};
use windows::core::{HSTRING, Interface as _, Result, w};
use windows_numerics::Vector2;

use crate::drawing::stroke::{FONT, Ink, Stroke, Tracer, baseline, line_height};

/// The resolution at which Direct2D does not scale.
const DEFAULT_DPI: f32 = 96.;

const TRANSPARENT: D2D1_COLOR_F = D2D1_COLOR_F {
    r: 0.,
    g: 0.,
    b: 0.,
    a: 0.,
};

const ROUND: D2D1_STROKE_STYLE_PROPERTIES1 = D2D1_STROKE_STYLE_PROPERTIES1 {
    startCap: D2D1_CAP_STYLE_ROUND,
    endCap: D2D1_CAP_STYLE_ROUND,
    dashCap: D2D1_CAP_STYLE_ROUND,
    lineJoin: D2D1_LINE_JOIN_ROUND,
    miterLimit: 1.,
    dashStyle: D2D1_DASH_STYLE_SOLID,
    dashOffset: 0.,
    transformType: D2D1_STROKE_TRANSFORM_TYPE_NORMAL,
};

/// Paints strokes on any Direct2D bitmap.
struct Painter {
    factory: ID2D1Factory1,
    texts: IDWriteFactory,
    context: ID2D1DeviceContext,
    brush: ID2D1SolidColorBrush,
    round: ID2D1StrokeStyle1,
    /// Below all the strokes.
    spotlight: Option<Arc<Stroke>>,
    /// The finished strokes, already painted: their cost goes unnoticed no
    /// matter how many there are.
    layer: Layer,
    /// The ones being dragged, which change in every frame, so they are not in a
    /// layer.
    dragged: Vec<Arc<Stroke>>,
    /// The finished ones that go above them. Only while dragging.
    above: Option<Layer>,
}

struct Layer {
    bitmap: ID2D1Bitmap1,
    /// The ones that are painted in it.
    strokes: Vec<Arc<Stroke>>,
}

impl Painter {
    /// The size is in physical pixels. Strokes are in logical ones, and `scale`
    /// is how many physical pixels there are in each.
    fn new(device: &ID3D11Device, width: u32, height: u32, scale: f32) -> Result<Self> {
        // SAFETY: the pointers are valid for each call.
        unsafe {
            let factory: ID2D1Factory1 =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let context = factory
                .CreateDevice(&device.cast::<IDXGIDevice>()?)?
                .CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            context.SetDpi(scale * DEFAULT_DPI, scale * DEFAULT_DPI);
            // The other one needs to know what is below.
            context.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let brush = context.CreateSolidColorBrush(&TRANSPARENT, None)?;
            let round = factory.CreateStrokeStyle(&ROUND, None)?;
            let layer = create_layer(&context, D2D_SIZE_U { width, height }, scale)?;
            let painter = Self {
                factory,
                texts: DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?,
                context,
                brush,
                round,
                spotlight: None,
                layer,
                dragged: Vec::new(),
                above: None,
            };
            painter.paint_layer(&painter.layer, &[], true)?;
            Ok(painter)
        }
    }

    /// Brings the layers up to date. The strokes whose indices are in `dragged`, from
    /// lowest to highest, are expected to change often.
    fn set_finished(&mut self, strokes: &[Arc<Stroke>], dragged: &[usize]) -> Result<()> {
        let spotlight = strokes.iter().rfind(|stroke| stroke.is_spotlight());
        self.spotlight = spotlight.cloned();
        let first = dragged.first().copied().unwrap_or(strokes.len());
        let (below, rest) = strokes.split_at(first);
        self.layer = self.update_layer(&self.layer, below.to_vec())?;
        self.dragged = dragged
            .iter()
            .map(|&index| strokes[index].clone())
            .collect();

        let rest = (first..).zip(rest);
        let above = rest.filter(|(index, _)| dragged.binary_search(index).is_err());
        let above: Vec<_> = above.map(|(_, stroke)| stroke.clone()).collect();
        self.above = match &self.above {
            _ if above.is_empty() => None,
            Some(layer) => Some(self.update_layer(layer, above)?),
            None => {
                let (mut dpi, mut same) = (0., 0.);
                // SAFETY: the pointers are valid for each call.
                let size = unsafe {
                    self.context.GetDpi(&mut dpi, &mut same);
                    self.layer.bitmap.GetPixelSize()
                };
                let layer = create_layer(&self.context, size, dpi / DEFAULT_DPI)?;
                self.paint_layer(&layer, &above, true)?;
                let strokes = above;
                Some(Layer { strokes, ..layer })
            }
        };
        Ok(())
    }

    /// Usually, there is only a new stroke to add.
    fn update_layer(&self, layer: &Layer, strokes: Vec<Arc<Stroke>>) -> Result<Layer> {
        let known = layer.strokes.len();
        let mut pairs = layer.strokes.iter().zip(&strokes);
        if strokes.len() < known || !pairs.all(|(a, b)| Arc::ptr_eq(a, b)) {
            self.paint_layer(layer, &strokes, true)?;
        } else if strokes.len() > known {
            self.paint_layer(layer, &strokes[known..], false)?;
        }
        Ok(Layer {
            // Only another reference to it.
            bitmap: layer.bitmap.clone(),
            strokes,
        })
    }

    fn paint_layer(&self, layer: &Layer, strokes: &[Arc<Stroke>], clear: bool) -> Result<()> {
        self.paint_on(&layer.bitmap, || {
            if clear {
                // SAFETY: the color is valid for the whole call.
                unsafe { self.context.Clear(Some(&TRANSPARENT)) };
            }
            let mut strokes = strokes.iter().filter(|stroke| !stroke.is_spotlight());
            strokes.try_for_each(|stroke| self.paint_stroke(stroke))
        })
    }

    /// Paints the finished strokes and, above them, `previews`. The last spotlight
    /// goes below everything.
    fn paint_frame<'a>(
        &self,
        target: &ID2D1Bitmap1,
        previews: impl Iterator<Item = &'a Stroke>,
    ) -> Result<()> {
        let (spotlights, previews): (Vec<_>, Vec<_>) = previews.partition(|s| s.is_spotlight());
        let spotlight = spotlights.into_iter().rfind(|stroke| !stroke.is_empty());
        let spotlight = spotlight.or(self.spotlight.as_deref());
        self.paint_on(target, || {
            // SAFETY: the color is valid for the whole call.
            unsafe { self.context.Clear(Some(&TRANSPARENT)) };
            if let Some(spotlight) = spotlight {
                self.paint_stroke(spotlight)?;
            }
            self.paint_bitmap(&self.layer);
            let mut dragged = self.dragged.iter().filter(|stroke| !stroke.is_spotlight());
            dragged.try_for_each(|stroke| self.paint_stroke(stroke))?;
            if let Some(above) = &self.above {
                self.paint_bitmap(above);
            }
            let mut previews = previews.into_iter();
            previews.try_for_each(|stroke| self.paint_stroke(stroke))
        })
    }

    fn paint_bitmap(&self, layer: &Layer) {
        // SAFETY: only called between `BeginDraw` and `EndDraw`, and the bitmap
        // belongs to this context.
        unsafe {
            self.context.DrawBitmap(
                &layer.bitmap,
                None,
                1.,
                D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
                None,
                None,
            );
        }
    }

    fn paint_on(&self, target: &ID2D1Bitmap1, paint: impl FnOnce() -> Result<()>) -> Result<()> {
        // SAFETY: each `BeginDraw` has its `EndDraw`, also when painting fails.
        unsafe {
            self.context.SetTarget(target);
            self.context.BeginDraw();
            let painted = paint();
            let ended = self.context.EndDraw(None, None);
            self.context.SetTarget(None);
            painted.and(ended)
        }
    }

    fn paint_stroke(&self, stroke: &Stroke) -> Result<()> {
        for layer in stroke.layers() {
            let path = self.build_path(|tracer| stroke.trace(&layer, tracer))?;
            let Rgba { r, g, b, a } = layer.color.into();
            // SAFETY: only called between `BeginDraw` and `EndDraw`, and the
            // pointers are valid for each call.
            unsafe {
                self.brush.SetColor(&D2D1_COLOR_F { r, g, b, a });
                match layer.ink {
                    Ink::Fill => self.context.FillGeometry(&path, &self.brush, None),
                    Ink::Line { width, dashes } => {
                        let style = self.line_style(dashes)?;
                        self.context
                            .DrawGeometry(&path, &self.brush, width.into(), &style);
                    }
                    Ink::Text => self.paint_text(stroke)?,
                }
            }
        }
        Ok(())
    }

    /// With the color of the brush.
    fn paint_text(&self, stroke: &Stroke) -> Result<()> {
        /// Lines do not wrap.
        const ENDLESS: f32 = 100_000.;
        let size = stroke.width();
        let height = f32::from(line_height(size));
        // SAFETY: only called between `BeginDraw` and `EndDraw`, and the pointers
        // are valid for each call.
        unsafe {
            let format = self.texts.CreateTextFormat(
                &HSTRING::from(FONT),
                None,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size.into(),
                w!(""),
            )?;
            format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            let spacing = DWRITE_LINE_SPACING_METHOD_UNIFORM;
            format.SetLineSpacing(spacing, height, baseline(size).into())?;
            for (corner, line) in stroke.lines() {
                let (left, top) = (f32::from(corner.x), f32::from(corner.y));
                let units: Vec<_> = line.encode_utf16().collect();
                let room = D2D_RECT_F {
                    left,
                    top,
                    right: left + ENDLESS,
                    bottom: top + height,
                };
                self.context.DrawText(
                    &units,
                    &format,
                    &room,
                    &self.brush,
                    D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
            }
        }
        Ok(())
    }

    /// For `dashes`, see [`Ink::Line`]. Direct2D measures them in the same way.
    fn line_style(&self, dashes: &[f32]) -> Result<ID2D1StrokeStyle1> {
        if dashes.is_empty() {
            return Ok(self.round.clone());
        }
        let dashed = D2D1_STROKE_STYLE_PROPERTIES1 {
            dashStyle: D2D1_DASH_STYLE_CUSTOM,
            ..ROUND
        };
        // SAFETY: the pointers are valid for the whole call.
        unsafe { self.factory.CreateStrokeStyle(&dashed, Some(dashes)) }
    }

    fn build_path(&self, trace: impl FnOnce(&mut PathTracer)) -> Result<ID2D1PathGeometry1> {
        // SAFETY: takes no pointers.
        unsafe {
            let path = self.factory.CreatePathGeometry()?;
            let mut tracer = PathTracer {
                sink: path.Open()?,
                is_figure_open: false,
            };
            trace(&mut tracer);
            tracer.end_figure(D2D1_FIGURE_END_OPEN);
            tracer.sink.Close()?;
            Ok(path)
        }
    }
}

struct PathTracer {
    sink: ID2D1GeometrySink,
    is_figure_open: bool,
}

// SAFETY, for both `impl`: the pointers are valid for each call, and calls in
// the wrong order only make closing the sink fail.
impl PathTracer {
    fn begin_figure(&mut self, start: Vector2) {
        self.end_figure(D2D1_FIGURE_END_OPEN);
        // Being filled makes no difference when only its lines are drawn.
        unsafe { self.sink.BeginFigure(start, D2D1_FIGURE_BEGIN_FILLED) };
        self.is_figure_open = true;
    }

    fn end_figure(&mut self, end: D2D1_FIGURE_END) {
        if std::mem::take(&mut self.is_figure_open) {
            unsafe { self.sink.EndFigure(end) };
        }
    }
}

impl Tracer for PathTracer {
    fn move_to(&mut self, to: Point<Pixels>) {
        self.begin_figure(vector(to));
    }

    fn line_to(&mut self, to: Point<Pixels>) {
        unsafe { self.sink.AddLine(vector(to)) };
    }

    fn curve_to(&mut self, to: Point<Pixels>, control: Point<Pixels>) {
        let curve = D2D1_QUADRATIC_BEZIER_SEGMENT {
            point1: vector(control),
            point2: vector(to),
        };
        unsafe { self.sink.AddQuadraticBezier(&curve) };
    }

    fn ellipse(&mut self, center: Point<Pixels>, radii: Point<Pixels>) {
        let (center, radii) = (vector(center), vector(radii));
        let [left, right] = [-1., 1.].map(|side| Vector2 {
            X: center.X + side * radii.X,
            Y: center.Y,
        });
        self.begin_figure(left);
        for point in [right, left] {
            let half = D2D1_ARC_SEGMENT {
                point,
                size: D2D_SIZE_F {
                    width: radii.X,
                    height: radii.Y,
                },
                rotationAngle: 0.,
                sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                arcSize: D2D1_ARC_SIZE_SMALL,
            };
            unsafe { self.sink.AddArc(&half) };
        }
        self.close();
    }

    fn close(&mut self) {
        self.end_figure(D2D1_FIGURE_END_CLOSED);
    }
}

fn vector(point: Point<Pixels>) -> Vector2 {
    Vector2 {
        X: point.x.into(),
        Y: point.y.into(),
    }
}

/// Paints the content of a window.
pub struct Renderer {
    painter: Painter,
    swap_chain: IDXGISwapChain2,
    back_buffer: ID2D1Bitmap1,
    frame_ready: HANDLE,
    /// What links the swap chain to the window, for as long as they live.
    _composition: (
        IDCompositionDevice,
        IDCompositionTarget,
        IDCompositionVisual,
    ),
}

impl Renderer {
    /// For the size and the scale, see [`Painter::new`]. There cannot be two
    /// for the same window.
    pub fn new(hwnd: HWND, width: u32, height: u32, scale: f32) -> Result<Self> {
        let device = create_device()?;
        let painter = Painter::new(&device, width, height, scale)?;
        // SAFETY: the window is alive and the pointers are valid for each call.
        unsafe {
            let factory: IDXGIFactory2 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0))?;
            let swap_chain: IDXGISwapChain2 = factory
                .CreateSwapChainForComposition(
                    &device,
                    &DXGI_SWAP_CHAIN_DESC1 {
                        Width: width,
                        Height: height,
                        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                        SampleDesc: DXGI_SAMPLE_DESC {
                            Count: 1,
                            Quality: 0,
                        },
                        BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                        BufferCount: 2,
                        SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
                        AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
                        Flags: DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT.0 as u32,
                        ..Default::default()
                    },
                    None,
                )?
                .cast()?;
            // Never more than one frame waiting to be shown.
            swap_chain.SetMaximumFrameLatency(1)?;
            // Direct3D 11 makes buffer 0 always be the one to paint on.
            let back_buffer = painter.context.CreateBitmapFromDxgiSurface(
                &swap_chain.GetBuffer::<IDXGISurface>(0)?,
                Some(&bitmap_properties(
                    D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                    scale,
                )),
            )?;

            let composition: IDCompositionDevice =
                DCompositionCreateDevice(&device.cast::<IDXGIDevice>()?)?;
            let target = composition.CreateTargetForHwnd(hwnd, true)?;
            let visual = composition.CreateVisual()?;
            visual.SetContent(&swap_chain)?;
            target.SetRoot(&visual)?;
            composition.Commit()?;

            Ok(Self {
                painter,
                frame_ready: swap_chain.GetFrameLatencyWaitableObject(),
                swap_chain,
                back_buffer,
                _composition: (composition, target, visual),
            })
        }
    }

    /// Signaled once for each frame that Windows is ready to take.
    pub fn frame_ready(&self) -> HANDLE {
        self.frame_ready
    }

    /// See [`Painter::set_finished`] and [`Painter::paint_frame`].
    pub fn paint<'a>(
        &mut self,
        finished: &[Arc<Stroke>],
        dragged: &[usize],
        previews: impl Iterator<Item = &'a Stroke>,
    ) -> Result<()> {
        self.painter.set_finished(finished, dragged)?;
        self.painter.paint_frame(&self.back_buffer, previews)?;
        // SAFETY: takes no pointers.
        unsafe { self.swap_chain.Present(1, DXGI_PRESENT(0)) }.ok()
    }
}

impl Drop for Renderer {
    fn drop(&mut self) {
        // SAFETY: the handle is ours and nobody uses it any more.
        let _ = unsafe { CloseHandle(self.frame_ready) };
    }
}

fn create_device() -> Result<ID3D11Device> {
    // The second one paints without a graphics card.
    create_device_of(D3D_DRIVER_TYPE_HARDWARE).or_else(|_| create_device_of(D3D_DRIVER_TYPE_WARP))
}

fn create_device_of(driver: D3D_DRIVER_TYPE) -> Result<ID3D11Device> {
    let mut device = None;
    // SAFETY: `device` is valid for the whole call.
    unsafe {
        D3D11CreateDevice(
            None,
            driver,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            None,
        )?;
    }
    Ok(device.expect("Direct3D returned success without a device"))
}

/// It has anything in it until it is cleared.
fn create_layer(context: &ID2D1DeviceContext, size: D2D_SIZE_U, scale: f32) -> Result<Layer> {
    let properties = bitmap_properties(D2D1_BITMAP_OPTIONS_TARGET, scale);
    Ok(Layer {
        // SAFETY: the pointers are valid for the whole call.
        bitmap: unsafe { context.CreateBitmap(size, None, 0, &properties) }?,
        strokes: Vec::new(),
    })
}

fn bitmap_properties(options: D2D1_BITMAP_OPTIONS, scale: f32) -> D2D1_BITMAP_PROPERTIES1 {
    D2D1_BITMAP_PROPERTIES1 {
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
        },
        dpiX: scale * DEFAULT_DPI,
        dpiY: scale * DEFAULT_DPI,
        bitmapOptions: options,
        colorContext: ManuallyDrop::new(None),
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use gpui_kit::{Hsla, point, px};
    use windows::Win32::Graphics::Direct2D::{D2D1_BITMAP_OPTIONS_CPU_READ, D2D1_MAP_OPTIONS_READ};
    use windows::Win32::Graphics::Direct3D11::{
        D3D11_QUERY_DESC, D3D11_QUERY_EVENT, ID3D11DeviceContext,
    };

    use super::*;
    use crate::drawing::pen::{Area, Fill, LineStyle};
    use crate::drawing::stroke::Shape;

    const SIZE: u32 = 100;
    /// In the order of the pixels: blue, green, red and alpha.
    const RED: [u8; 4] = [0, 0, 255, 255];
    const CLEAR: [u8; 4] = [0; 4];

    fn painter(scale: f32) -> Painter {
        Painter::new(&create_device().unwrap(), SIZE, SIZE, scale).unwrap()
    }

    fn stroke(shape: Shape, color: Hsla, points: &[(f32, f32)]) -> Arc<Stroke> {
        let mut points = points.iter().map(|&(x, y)| point(px(x), px(y)));
        let mut stroke = Stroke::new(shape, points.next().unwrap(), color, px(4.));
        points.for_each(|point| {
            stroke.drag_to(point, Default::default());
        });
        Arc::new(stroke)
    }

    fn red(shape: Shape, points: &[(f32, f32)]) -> Arc<Stroke> {
        stroke(shape, gpui_kit::red(), points)
    }

    fn bitmap(
        painter: &Painter,
        (width, height): (u32, u32),
        options: D2D1_BITMAP_OPTIONS,
    ) -> ID2D1Bitmap1 {
        let size = D2D_SIZE_U { width, height };
        unsafe {
            let (mut dpi, mut dpi_y) = (0., 0.);
            painter.context.GetDpi(&mut dpi, &mut dpi_y);
            let properties = bitmap_properties(options, dpi / DEFAULT_DPI);
            painter.context.CreateBitmap(size, None, 0, &properties)
        }
        .unwrap()
    }

    /// Paints a frame and returns a function to look up its pixels.
    fn frame(
        painter: &Painter,
        previews: &[Arc<Stroke>],
    ) -> impl Fn(usize, usize) -> [u8; 4] + use<> {
        let size = (SIZE, SIZE);
        let target = bitmap(painter, size, D2D1_BITMAP_OPTIONS_TARGET);
        let previews = previews.iter().map(|stroke| &**stroke);
        painter.paint_frame(&target, previews).unwrap();
        let options = D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW;
        let copy = bitmap(painter, size, options);
        let pixels: Vec<[u8; 4]> = unsafe {
            copy.CopyFromBitmap(None, &target, None).unwrap();
            let map = copy.Map(D2D1_MAP_OPTIONS_READ).unwrap();
            let pixels = (0..SIZE)
                .flat_map(|y| {
                    let row = map.bits.add((y * map.pitch) as usize).cast::<[u8; 4]>();
                    (0..SIZE as usize).map(move |x| row.add(x).read())
                })
                .collect();
            copy.Unmap().unwrap();
            pixels
        };
        move |x, y| pixels[y * SIZE as usize + x]
    }

    #[test]
    fn paints_finished_strokes_and_previews() {
        let mut painter = painter(1.);
        let line = red(Shape::Freehand, &[(10., 20.), (50., 20.), (90., 20.)]);
        let dot = red(Shape::Freehand, &[(80., 80.)]);
        let preview = red(Shape::Freehand, &[(50., 40.), (50., 90.)]);

        painter
            .set_finished(std::slice::from_ref(&line), &[])
            .unwrap();
        painter.set_finished(&[line, dot.clone()], &[]).unwrap();
        let at = frame(&painter, &[preview]);
        assert_eq!([at(50, 20), at(80, 80), at(50, 60)], [RED; 3]);
        assert_eq!(at(20, 60), CLEAR);

        painter.set_finished(&[dot], &[]).unwrap();
        let at = frame(&painter, &[]);
        assert_eq!([at(50, 20), at(50, 60)], [CLEAR; 2]);
        assert_eq!(at(80, 80), RED);

        painter.set_finished(&[], &[]).unwrap();
        assert_eq!(frame(&painter, &[])(80, 80), CLEAR);
    }

    #[test]
    fn paints_every_shape() {
        let painter = painter(1.);
        let corners = [(20., 20.), (80., 60.)];

        for shape in [Shape::Rectangle, Shape::Ellipse] {
            let at = frame(&painter, &[red(shape, &corners)]);
            let sides = [at(50, 20), at(80, 40), at(50, 60), at(20, 40)];
            assert_eq!(sides, [RED; 4], "{shape:?}");
            assert_eq!([at(50, 40), at(50, 80)], [CLEAR; 2], "{shape:?}");
            let corner = if shape == Shape::Rectangle {
                RED
            } else {
                CLEAR
            };
            assert_eq!(at(20, 20), corner, "{shape:?}");
        }

        let at = frame(&painter, &[red(Shape::Arrow, &[(20., 50.), (80., 50.)])]);
        // The barbs are 16 px long, at 30° from the shaft.
        assert_eq!([at(50, 50), at(70, 44), at(70, 55)], [RED; 3]);
        assert_eq!([at(30, 44), at(50, 40)], [CLEAR; 2]);

        for shape in [Shape::Rectangle, Shape::Ellipse] {
            let at = frame(&painter, &[red(shape, &[(20., 50.), (80., 50.)])]);
            assert_eq!(at(50, 50), RED, "flat {shape:?}");
        }
    }

    #[test]
    fn paints_every_style() {
        let painter = painter(1.);
        for style in LineStyle::ALL {
            let line = |shape| {
                let mut line = Stroke::new(shape, point(px(6.), px(50.)), gpui_kit::red(), px(4.))
                    .with_style(style);
                line.drag_to(point(px(94.), px(50.)), Default::default());
                Arc::new(line)
            };
            for shape in [Shape::Freehand, Shape::Line, Shape::Arrow] {
                let at = frame(&painter, &[line(shape)]);
                let row: Vec<_> = (6..70).map(|x| at(x, 50)).collect();
                let gaps = row
                    .windows(2)
                    .filter(|pair| pair[0] != CLEAR && pair[1] == CLEAR);
                let expected = match style {
                    LineStyle::Solid => 0..=0,
                    LineStyle::Dashed => 3..=4,
                    LineStyle::Dotted => 7..=8,
                    LineStyle::DashDot => 4..=5,
                };
                let gaps = gaps.count();
                assert!(expected.contains(&gaps), "{gaps} in {style:?} {shape:?}");
                // It starts with a dash or a dot, as thick as a solid line.
                assert_eq!([at(6, 49), at(6, 50)], [RED; 2], "{style:?}");
                if shape == Shape::Arrow {
                    assert_eq!([at(84, 44), at(84, 55)], [RED; 2], "the head of {style:?}");
                }
            }
        }
    }

    #[test]
    fn paints_the_inside() {
        let painter = painter(1.);
        for shape in [Shape::Rectangle, Shape::Ellipse] {
            let paint = |color: Hsla, fill| {
                let stroke = stroke(shape, color, &[(20., 20.), (80., 60.)]);
                let stroke = Arc::into_inner(stroke).unwrap().with_fill(fill);
                frame(&painter, &[Arc::new(stroke)])
            };
            let at = paint(gpui_kit::red(), Fill::Tinted);
            assert_eq!(at(50, 40), [0, 0, 64, 64], "a quarter of {shape:?}");
            assert_eq!([at(50, 20), at(80, 40)], [RED; 2], "{shape:?}");

            // All the same, up to where the lines would get.
            let at = paint(gpui_kit::red().opacity(0.4), Fill::Solid);
            for (x, y) in [(50, 40), (50, 19), (50, 22), (19, 40), (80, 40)] {
                assert_eq!(at(x, y), [0, 0, 102, 102], "{shape:?} at {x}, {y}");
            }
            assert_eq!([at(50, 16), at(84, 40)], [CLEAR; 2], "{shape:?}");
        }
    }

    #[test]
    fn paints_numbers() {
        let number = |number, color| {
            let position = point(px(50.), px(50.));
            Arc::new(Stroke::new(Shape::Number(number), position, color, px(80.)))
        };
        let painter = painter(1.);
        let at = frame(&painter, &[number(1, gpui_kit::red())]);
        assert_eq!([at(50, 14), at(14, 50), at(30, 50)], [RED; 3]);
        assert_eq!([at(50, 6), at(20, 20)], [CLEAR; 2]);
        assert!((45..60).any(|x| at(x, 50) == [255; 4]), "a white line");
        let at = frame(&painter, &[number(1, gpui_kit::white())]);
        assert!((45..60).any(|x| at(x, 50) == [0, 0, 0, 255]), "a black one");
    }

    #[test]
    fn paints_texts() {
        let text = |content: &'static str, size: f32| {
            let position = point(px(10.), px(50.));
            let (color, width) = (gpui_kit::red(), px(80.));
            Arc::new(Stroke::text(
                position,
                color,
                px(size),
                content.into(),
                width,
            ))
        };
        let painter = painter(1.);
        let rows = |at: &dyn Fn(usize, usize) -> [u8; 4]| {
            let rows = (0..SIZE as usize).filter(|&y| (0..60).any(|x| at(x, y) == RED));
            rows.collect::<Vec<_>>()
        };
        // Around the position, also when it is larger.
        for size in [20., 40.] {
            let rows = rows(&frame(&painter, &[text("H", size)]));
            assert!(rows.contains(&50), "{rows:?}");
            let height = rows.len() as f32 / size;
            assert!((0.65..0.75).contains(&height), "{height} at {size}");
        }
        let one = rows(&frame(&painter, &[text("H", 20.)]));
        let two = rows(&frame(&painter, &[text("H\nH", 20.)]));
        assert_eq!(two[..one.len()], one, "the first line stays");
        let second: Vec<_> = two[one.len()..].iter().map(|y| y - 27).collect();
        assert!(second[0].abs_diff(one[0]) <= 1, "{two:?}");
    }

    #[test]
    fn what_is_dragged_keeps_its_place_among_the_others() {
        let line = |color, y: f32| stroke(Shape::Line, color, &[(5., y), (95., y)]);
        let across = |x: f32| stroke(Shape::Line, gpui_kit::blue(), &[(x, 5.), (x, 95.)]);
        let (below, above) = (line(gpui_kit::red(), 30.), line(gpui_kit::red(), 70.));
        let mut painter = painter(1.);
        let mut strokes = [below, across(20.), above];
        painter.set_finished(&strokes, &[]).unwrap();
        for x in [40., 60.] {
            strokes[1] = across(x);
            painter.set_finished(&strokes, &[1]).unwrap();
            let at = frame(&painter, &[]);
            let x = x as usize;
            assert_ne!(at(x, 30), RED, "above the first one");
            assert_eq!([at(x, 70), at(10, 30), at(90, 70)], [RED; 3]);
            assert_eq!(at(20, 50), CLEAR, "it is no longer there");
        }
        painter.set_finished(&strokes, &[]).unwrap();
        assert!(painter.above.is_none());
        let at = frame(&painter, &[]);
        assert_eq!([at(60, 70), at(40, 50)], [RED, CLEAR]);
        assert_ne!(at(60, 30), RED);
    }

    #[test]
    fn the_spotlight_goes_below_everything() {
        let spotlight = |area, from: (f32, f32), to: (f32, f32)| {
            let color = gpui_kit::black().opacity(0.6);
            stroke(Shape::Spotlight(area), color, &[from, to])
        };
        const DARK: [u8; 4] = [0, 0, 0, 153];
        let mut painter = painter(1.);
        let line = red(Shape::Line, &[(5., 50.), (95., 50.)]);
        let first = spotlight(Area::Rectangle, (20., 20.), (80., 80.));
        painter.set_finished(&[line, first], &[]).unwrap();
        let at = frame(&painter, &[]);
        assert_eq!([at(10, 50), at(50, 50)], [RED; 2], "the line is above");
        assert_eq!([at(10, 10), at(90, 90), at(50, 10)], [DARK; 3]);
        assert_eq!([at(50, 30), at(22, 40)], [CLEAR; 2]);

        // While marking another one, only that one counts.
        let second = spotlight(Area::Ellipse, (60., 0.), (100., 40.));
        let at = frame(&painter, &[second]);
        assert_eq!([at(50, 30), at(62, 2)], [DARK; 2]);
        assert_eq!(at(80, 20), CLEAR);
        // Unless it is only a click so far.
        let click = spotlight(Area::Ellipse, (60., 0.), (60., 0.));
        assert_eq!(frame(&painter, &[click])(50, 30), CLEAR);
    }

    #[test]
    fn a_double_arrow_has_two_heads() {
        let points = [(20., 50.), (80., 50.)];
        let at = frame(&painter(1.), &[red(Shape::DoubleArrow, &points)]);
        for x in [30, 70] {
            assert_eq!([at(x, 44), at(x, 55)], [RED; 2], "at {x}");
        }
        assert_eq!(at(50, 44), CLEAR);
    }

    #[test]
    fn a_translucent_stroke_does_not_darken_where_it_crosses_itself() {
        let points = [(50., 10.), (50., 90.), (90., 90.), (90., 50.), (10., 50.)];
        let color = gpui_kit::red().opacity(0.4);
        let at = frame(&painter(1.), &[stroke(Shape::Freehand, color, &points)]);
        // The color is multiplied by the opacity, 40 % of 255.
        assert_eq!(at(50, 25), [0, 0, 102, 102]);
        let crossing = (45..55).map(|x| at(x, 50));
        assert!(crossing.into_iter().all(|pixel| pixel[3] <= 102));
    }

    #[test]
    fn scales_to_the_resolution_of_the_display() {
        for scale in [1., 1.25, 1.5, 2.] {
            let mut painter = painter(scale);
            let line = red(Shape::Freehand, &[(0., 20.), (40., 20.)]);
            painter.set_finished(&[line], &[]).unwrap();
            let at = frame(&painter, &[]);
            assert_eq!(at(20, (20. * scale) as usize), RED, "at {scale}");
            let thickness: f32 = (0..SIZE as usize)
                .map(|y| f32::from(at(20, y)[3]) / 255.)
                .sum();
            assert!(
                (thickness - 4. * scale).abs() < 0.1,
                "{thickness} at {scale}"
            );
        }
    }

    #[test]
    fn a_window_can_get_a_new_renderer() {
        use windows::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, WS_EX_NOREDIRECTIONBITMAP, WS_POPUP,
        };
        let class = windows::core::w!("Static");
        let style = WS_EX_NOREDIRECTIONBITMAP;
        let size = SIZE as i32;
        // Never shown.
        let hwnd = unsafe {
            CreateWindowExW(
                style, class, None, WS_POPUP, 0, 0, size, size, None, None, None, None,
            )
        }
        .unwrap();
        let line = red(Shape::Freehand, &[(10., 20.), (90., 20.)]);
        for size in [SIZE, 2 * SIZE] {
            let mut renderer = Renderer::new(hwnd, size, size, 1.).unwrap();
            renderer
                .paint(std::slice::from_ref(&line), &[], std::iter::empty())
                .unwrap();
        }
        unsafe { DestroyWindow(hwnd) }.unwrap();
    }

    /// `cargo test --release -- --ignored --nocapture frame_time`
    #[test]
    #[ignore = "a measurement, not a check"]
    fn frame_time() {
        const DISPLAYS: (u32, u32) = (5760, 1080);
        const FRAMES: u32 = 200;
        let device = create_device().unwrap();
        let mut painter = Painter::new(&device, DISPLAYS.0, DISPLAYS.1, 1.).unwrap();
        let target = bitmap(&painter, DISPLAYS, D2D1_BITMAP_OPTIONS_TARGET);
        let (gpu, gpu_done) = unsafe {
            let mut query = None;
            let description = D3D11_QUERY_DESC {
                Query: D3D11_QUERY_EVENT,
                MiscFlags: 0,
            };
            device.CreateQuery(&description, Some(&mut query)).unwrap();
            (device.GetImmediateContext().unwrap(), query.unwrap())
        };
        let wait_for_gpu = |gpu: &ID3D11DeviceContext| unsafe {
            gpu.End(&gpu_done);
            gpu.Flush();
            let mut done = 0_i32;
            while done == 0 {
                let size = size_of::<i32>() as u32;
                gpu.GetData(&gpu_done, Some((&raw mut done).cast()), size, 0)
                    .unwrap();
            }
        };
        let milliseconds = |time: Duration| time.as_secs_f64() * 1000.;
        // Loops, with about 8 px between points, like a fast scribble.
        let scribble = |points: u32, y: f32| {
            let points: Vec<_> = (0..points)
                .map(|i| {
                    let angle = i as f32 * 8. / 150.;
                    let x = 400. + i as f32;
                    (x + 150. * angle.cos(), y + 150. * angle.sin())
                })
                .collect();
            red(Shape::Freehand, &points)
        };

        let solid = [10, 100, 1_000, 5_000].map(|points| (points, LineStyle::Solid));
        let dotted = [1_000, 5_000].map(|points| (points, LineStyle::Dotted));
        for (points, style) in solid.into_iter().chain(dotted) {
            let stroke = Arc::into_inner(scribble(points, 500.)).unwrap();
            let stroke = stroke.with_style(style);
            let (mut cpu, mut total) = (Duration::ZERO, Duration::ZERO);
            for _ in 0..FRAMES {
                let start = Instant::now();
                painter
                    .paint_frame(&target, std::iter::once(&stroke))
                    .unwrap();
                cpu += start.elapsed();
                wait_for_gpu(&gpu);
                total += start.elapsed();
            }
            println!(
                "{points:>5} points, {style:?}: {:>8.3} ms CPU, {:>8.3} ms with the GPU",
                milliseconds(cpu / FRAMES),
                milliseconds(total / FRAMES),
            );
        }

        let strokes: Vec<_> = (0..300).map(|i| scribble(200, i as f32)).collect();
        painter.set_finished(&strokes, &[]).unwrap();
        wait_for_gpu(&gpu);
        let start = Instant::now();
        painter.set_finished(&strokes[1..], &[]).unwrap();
        let cpu = start.elapsed();
        wait_for_gpu(&gpu);
        println!(
            "Erasing one of 300 strokes: {:>8.3} ms CPU, {:>8.3} ms with the GPU",
            milliseconds(cpu),
            milliseconds(start.elapsed()),
        );

        let mut strokes = strokes;
        painter.set_finished(&strokes, &[150]).unwrap();
        wait_for_gpu(&gpu);
        let start = Instant::now();
        for i in 0..FRAMES {
            strokes[150] = scribble(200, i as f32);
            painter.set_finished(&strokes, &[150]).unwrap();
            painter.paint_frame(&target, std::iter::empty()).unwrap();
            wait_for_gpu(&gpu);
        }
        println!(
            "Dragging one of 300 strokes: {:>8.3} ms with the GPU",
            milliseconds(start.elapsed() / FRAMES),
        );
    }
}

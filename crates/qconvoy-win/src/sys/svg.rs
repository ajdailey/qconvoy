//! SVG to pixels through Direct2D's SVG renderer (Windows 10 1703 and
//! later) on a WIC bitmap: software rendering, no device.

use std::cell::RefCell;
use std::mem::ManuallyDrop;

use windows::Win32::Graphics::Direct2D::Common::{
    D2D_SIZE_F, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_RENDER_TARGET_PROPERTIES,
    D2D1_RENDER_TARGET_TYPE_SOFTWARE, D2D1CreateFactory, ID2D1DeviceContext5, ID2D1Factory,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory,
    WICBitmapCacheOnLoad, WICRect,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
};
use windows::Win32::UI::Shell::SHCreateMemStream;
use windows::core::Interface;
use windows_numerics::Matrix3x2;

use super::gdi::Pixels;

struct Factories {
    d2d: ID2D1Factory,
    wic: IWICImagingFactory,
}

// ManuallyDrop: factories still cached when the thread-local is destroyed
// are leaked. On the main thread that is inside process exit, after the
// thread pool is shut down, and a Direct2D release there under WARP raises
// STATUS_INVALID_PARAMETER.
thread_local!(static FACTORIES: ManuallyDrop<RefCell<Option<Factories>>> =
    const { ManuallyDrop::new(RefCell::new(None)) });

fn factories() -> windows::core::Result<(ID2D1Factory, IWICImagingFactory)> {
    FACTORIES.with(|f| {
        if let Some(f) = f.borrow().as_ref() {
            return Ok((f.d2d.clone(), f.wic.clone()));
        }
        // SAFETY: COM is initialized on this thread by process::init or
        // on_worker.
        let made = unsafe {
            Factories {
                d2d: D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?,
                wic: CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?,
            }
        };
        let out = (made.d2d.clone(), made.wic.clone());
        *f.borrow_mut() = Some(made);
        Ok(out)
    })
}

/// Releases this thread's cached factories; the next render makes new ones.
/// Call on the UI thread after its last render, while COM is initialized.
pub fn release() {
    let _ = FACTORIES.try_with(|f| f.borrow_mut().take());
}

/// Runs `f`, which renders, on a worker thread: COM is initialized for the
/// call, and the thread's factories are released before COM is
/// uninitialized, on a panic too.
pub fn on_worker<T>(f: impl FnOnce() -> T) -> T {
    struct Scope(bool);
    impl Drop for Scope {
        fn drop(&mut self) {
            release();
            if self.0 {
                // SAFETY: pairs the successful CoInitializeEx of this scope,
                // on the same thread, after every COM object it made is
                // released.
                unsafe { CoUninitialize() };
            }
        }
    }
    // SAFETY: plain call; a failure leaves COM as it was and skips the
    // pairing uninitialize.
    let _scope = Scope(unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok());
    f()
}

/// Renders `svg`, whose root is `native` px square, at `side` px.
pub fn render(svg: &str, native: f32, side: i32) -> windows::core::Result<Pixels> {
    let (d2d, wic) = factories()?;
    let px = u32::try_from(side.max(1)).unwrap_or(16);
    // SAFETY: every interface is used on this thread within the call; the
    // copy buffer is sized from the bitmap.
    unsafe {
        let bitmap =
            wic.CreateBitmap(px, px, &GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnLoad)?;
        let props = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            ..Default::default()
        };
        let target = d2d.CreateWicBitmapRenderTarget(&bitmap, &props)?;
        let dc: ID2D1DeviceContext5 = target.cast()?;
        let stream = SHCreateMemStream(Some(svg.as_bytes()))
            .ok_or_else(|| windows::core::Error::from(windows::Win32::Foundation::E_OUTOFMEMORY))?;
        let doc = dc.CreateSvgDocument(
            &stream,
            D2D_SIZE_F {
                width: native,
                height: native,
            },
        )?;
        let scale = px as f32 / native;
        dc.BeginDraw();
        dc.Clear(Some(&D2D1_COLOR_F::default()));
        dc.SetTransform(&Matrix3x2::scale(scale, scale));
        dc.DrawSvgDocument(&doc);
        dc.EndDraw(None, None)?;
        let stride = px.saturating_mul(4);
        let mut bgra = vec![0u8; usize::try_from(stride.saturating_mul(px)).unwrap_or(0)];
        let all = WICRect {
            X: 0,
            Y: 0,
            Width: side,
            Height: side,
        };
        bitmap.CopyPixels(&all, stride, &mut bgra)?;
        Ok(Pixels { side, bgra })
    }
}

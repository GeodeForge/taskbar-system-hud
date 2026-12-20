//! The GeodeForge band, as on the studio's web pages: the wordmark, the geode cluster and the strapline in a row,
//! drawn across the top of the log and settings windows. The words are white on a dark page and near-black on a
//! light one.

use crate::look::Look;
use std::cell::RefCell;
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED};

/// The height of the band's row, at 96 dots an inch.
pub const HEIGHT: i32 = 60;
/// The middle of the wordmark, and of Contact us at the band's right end, whose letters are smaller.
pub const LEVEL: i32 = HEIGHT / 2 + 2;
/// How tall Contact us is there.
pub const LINK: i32 = 28;
const HEIGHTS: [i32; 3] = [24, 46, 14];
const GAP: i32 = 16;

const WORDMARK_LIGHT: &[u8] = include_bytes!("../assets/band/wordmark-light-text.png");
const WORDMARK_DARK: &[u8] = include_bytes!("../assets/band/wordmark-dark-text.png");
const STRAP_LIGHT: &[u8] = include_bytes!("../assets/band/strapline-light-text.png");
const STRAP_DARK: &[u8] = include_bytes!("../assets/band/strapline-dark-text.png");
const CLUSTER: &[u8] = include_bytes!("../assets/band/cluster.png");

/// A picture in premultiplied blue, green, red and alpha, top row first.
struct Picture {
    width: i32,
    height: i32,
    pixels: Vec<u8>,
}

/// Reads a PNG and scales it to a height, by Windows' own image reader.
fn decode(png: &[u8], height: i32) -> Option<Picture> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let factory: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let stream = factory.CreateStream().ok()?;
        stream.InitializeFromMemory(png).ok()?;
        let decoder = factory.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand).ok()?;
        let frame = decoder.GetFrame(0).ok()?;
        let (mut w, mut h) = (0u32, 0u32);
        frame.GetSize(&mut w, &mut h).ok()?;
        if w == 0 || h == 0 {
            return None;
        }
        let height = height.max(1) as u32;
        let width = ((w as u64 * height as u64 + h as u64 / 2) / h as u64).max(1) as u32;
        let scaler = factory.CreateBitmapScaler().ok()?;
        scaler.Initialize(&frame, width, height, WICBitmapInterpolationModeHighQualityCubic).ok()?;
        let converter = factory.CreateFormatConverter().ok()?;
        converter
            .Initialize(&scaler, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)
            .ok()?;
        let mut pixels = vec![0u8; width as usize * height as usize * 4];
        converter.CopyPixels(std::ptr::null(), width * 4, &mut pixels).ok()?;
        Some(Picture { width: width as i32, height: height as i32, pixels })
    }
}

thread_local! {
    static MADE: RefCell<Option<((i32, bool), Vec<Picture>)>> = const { RefCell::new(None) };
}

/// Draws one picture with its transparency onto a device context.
unsafe fn blend(dc: HDC, x: i32, y: i32, p: &Picture) {
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: p.width,
            biHeight: -p.height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits = std::ptr::null_mut();
    let Ok(bitmap) = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0) else { return };
    if bits.is_null() {
        let _ = DeleteObject(bitmap.into());
        return;
    }
    std::ptr::copy_nonoverlapping(p.pixels.as_ptr(), bits as *mut u8, p.pixels.len());
    let memory = CreateCompatibleDC(Some(dc));
    let old = SelectObject(memory, bitmap.into());
    let how = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
    let _ = AlphaBlend(dc, x, y, p.width, p.height, memory, 0, 0, p.width, p.height, how);
    SelectObject(memory, old);
    let _ = DeleteDC(memory);
    let _ = DeleteObject(bitmap.into());
}

/// Draws the band centred across the top of a window's client area. A window too narrow for all of it shows the
/// wordmark and the cluster, and one narrower still the cluster alone. `beside` is the room at the right end that
/// Contact us takes; as much is kept free at the left, so that the band stays in the middle.
pub unsafe fn paint(dc: HDC, area: &RECT, look: &Look, beside: i32) {
    let dark = look.palette.dark;
    let key = (look.px(100), dark);
    MADE.with(|made| {
        let mut made = made.borrow_mut();
        if made.as_ref().map(|m| m.0) != Some(key) {
            let (words, strap) = if dark { (WORDMARK_LIGHT, STRAP_LIGHT) } else { (WORDMARK_DARK, STRAP_DARK) };
            let pictures: Option<Vec<Picture>> =
                [(words, HEIGHTS[0]), (CLUSTER, HEIGHTS[1]), (strap, HEIGHTS[2])].iter().map(|(png, h)| decode(png, look.px(*h))).collect();
            *made = pictures.map(|p| (key, p));
        }
        let Some((_, pictures)) = made.as_ref() else { return };
        let room = area.right - area.left - 2 * beside.max(look.px(12));
        let gap = look.px(GAP);
        let width = |parts: &[&Picture]| parts.iter().map(|p| p.width).sum::<i32>() + gap * (parts.len() as i32 - 1);
        let all: Vec<&Picture> = pictures.iter().collect();
        let shown: Vec<&Picture> = [all.clone(), all[..2].to_vec(), all[1..2].to_vec()]
            .into_iter()
            .find(|parts| width(parts) <= room)
            .unwrap_or_else(|| all[1..2].to_vec());
        let mut x = area.left + (area.right - area.left - width(&shown)) / 2;
        // With all three, the cluster sits in the very middle, over the gap between a window's two columns, and the
        // words
        // either side of it.
        if let [words, cluster, strap] = shown[..] {
            let side = words.width.max(strap.width) + gap;
            if 2 * side + cluster.width <= room {
                x = area.left + (area.right - area.left - cluster.width) / 2 - gap - words.width;
            }
        }
        let middle = area.top + look.px(LEVEL);
        for p in shown {
            blend(dc, x, middle - p.height / 2, p);
            x += p.width + gap;
        }
    });
}

// D:\Codex Project\QuickLensTranslate\rust\src\capture.rs
// Language: Rust | File: rust/src/capture.rs | Runtime: Win32 Native | Target: QuickLensTranslate

use std::ptr;
use windows::core::Interface;
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GdiFlush, GetDC,
    ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, CAPTUREBLT, DIB_RGB_COLORS,
    HBITMAP, HDC, SRCCOPY,
};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_ContainerFormatPng, GUID_WICPixelFormat32bppBGRA,
    GUID_WICPixelFormat32bppPBGRA, IWICBitmapDecoder, IWICImagingFactory,
    WICBitmapDitherTypeNone, WICBitmapEncoderNoCache, WICBitmapPaletteTypeMedianCut,
    WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::System::Com::StructuredStorage::CreateStreamOnHGlobal;
use windows::Win32::System::Com::{CoCreateInstance, IStream, CLSCTX_INPROC_SERVER, STATFLAG_NONAME};
use windows::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN,
    SM_YVIRTUALSCREEN,
};

pub struct CapturedScreen {
    pub width: i32,
    pub height: i32,
    pub virtual_x: i32,
    pub virtual_y: i32,
    pub bgra_premul: Vec<u8>,
}

pub fn synthetic_test_screen(width: i32, height: i32) -> CapturedScreen {
    let w = width.max(64);
    let h = height.max(64);
    let mut buf = vec![0u8; (w as usize) * (h as usize) * 4];
    for px in buf.chunks_exact_mut(4) {
        // Dark slate BGRA (#FF0F172A)
        px[0] = 0x2A;
        px[1] = 0x17;
        px[2] = 0x0F;
        px[3] = 0xFF;
    }
    CapturedScreen {
        width: w,
        height: h,
        virtual_x: 0,
        virtual_y: 0,
        bgra_premul: buf,
    }
}

pub fn capture_virtual_screen() -> Result<CapturedScreen, String> {
    let virtual_x = unsafe { GetSystemMetrics(SM_XVIRTUALSCREEN) };
    let virtual_y = unsafe { GetSystemMetrics(SM_YVIRTUALSCREEN) };
    let width = unsafe { GetSystemMetrics(SM_CXVIRTUALSCREEN) };
    let height = unsafe { GetSystemMetrics(SM_CYVIRTUALSCREEN) };

    if width <= 0 || height <= 0 {
        return Err("invalid virtual screen bounds".to_string());
    }

    let screen_dc = unsafe { GetDC(None) };
    if screen_dc.is_invalid() {
        return Err("GetDC(screen) failed".to_string());
    }

    let result = capture_from_dc(screen_dc, virtual_x, virtual_y, width, height);
    unsafe {
        let _ = ReleaseDC(None, screen_dc);
    }
    result
}

fn capture_from_dc(
    screen_dc: HDC,
    virtual_x: i32,
    virtual_y: i32,
    width: i32,
    height: i32,
) -> Result<CapturedScreen, String> {
    let mem_dc = unsafe { CreateCompatibleDC(Some(screen_dc)) };
    if mem_dc.is_invalid() {
        return Err("CreateCompatibleDC failed".to_string());
    }

    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height, // top-down DIB
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            biSizeImage: 0,
            biXPelsPerMeter: 0,
            biYPelsPerMeter: 0,
            biClrUsed: 0,
            biClrImportant: 0,
        },
        bmiColors: [Default::default()],
    };

    let mut bits_ptr: *mut core::ffi::c_void = ptr::null_mut();
    let dib: HBITMAP = unsafe {
        CreateDIBSection(Some(screen_dc), &bmi, DIB_RGB_COLORS, &mut bits_ptr, None, 0)
            .map_err(|e| format!("CreateDIBSection failed: {e}"))?
    };

    let old_obj = unsafe { SelectObject(mem_dc, dib.into()) };
    let mut blt_res = unsafe {
        BitBlt(
            mem_dc,
            0,
            0,
            width,
            height,
            Some(screen_dc),
            virtual_x,
            virtual_y,
            SRCCOPY | CAPTUREBLT,
        )
    };
    let first_err = blt_res.as_ref().err().map(|e| format!("{e}"));
    if blt_res.is_err() {
        blt_res = unsafe {
            BitBlt(
                mem_dc,
                0,
                0,
                width,
                height,
                Some(screen_dc),
                virtual_x,
                virtual_y,
                SRCCOPY,
            )
        };
    }
    let _ = unsafe { GdiFlush() };

    let byte_len = (width as usize) * (height as usize) * 4;
    let mut bgra_premul = Vec::with_capacity(byte_len);
    if blt_res.is_ok() && !bits_ptr.is_null() {
        let src = unsafe { std::slice::from_raw_parts(bits_ptr as *const u8, byte_len) };
        bgra_premul.extend_from_slice(src);
        // Critical: desktop BitBlt leaves alpha channel at 0x00; force opaque 0xFF for Direct2D.
        for px in bgra_premul.chunks_exact_mut(4) {
            px[3] = 0xFF;
        }
    }

    unsafe {
        SelectObject(mem_dc, old_obj);
        let _ = DeleteObject(dib.into());
        let _ = DeleteDC(mem_dc);
    }

    if let Err(e) = blt_res {
        return Err(format!(
            "BitBlt desktop capture failed (CAPTUREBLT={first_err:?}, SRCCOPY={e}, rect={virtual_x},{virtual_y} {width}x{height}, old_obj_invalid={}, bits_null={})",
            old_obj.is_invalid(),
            bits_ptr.is_null()
        ));
    }
    if bgra_premul.len() != byte_len {
        return Err("BitBlt desktop capture buffer mismatch".to_string());
    }

    Ok(CapturedScreen {
        width,
        height,
        virtual_x,
        virtual_y,
        bgra_premul,
    })
}

fn create_wic_factory() -> Result<IWICImagingFactory, String> {
    unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }
        .map_err(|e| format!("CoCreateInstance(WIC) failed: {e}"))
}

fn create_memory_stream(initial_bytes: Option<&[u8]>) -> Result<IStream, String> {
    let stream = unsafe { CreateStreamOnHGlobal(Default::default(), true) }
        .map_err(|e| format!("CreateStreamOnHGlobal failed: {e}"))?;
    if let Some(bytes) = initial_bytes {
        let mut written = 0u32;
        let hr = unsafe {
            stream.Write(bytes.as_ptr() as *const core::ffi::c_void, bytes.len() as u32, Some(&mut written))
        };
        if hr.is_err() || written as usize != bytes.len() {
            return Err("IStream::Write failed".to_string());
        }
        let _ = unsafe { stream.Seek(0, windows::Win32::System::Com::STREAM_SEEK_SET, None) };
    }
    Ok(stream)
}

fn read_all_stream(stream: &IStream) -> Result<Vec<u8>, String> {
    let mut stat = Default::default();
    unsafe { stream.Stat(&mut stat, STATFLAG_NONAME) }
        .map_err(|e| format!("IStream::Stat failed: {e}"))?;
    let total = stat.cbSize as usize;
    let _ = unsafe { stream.Seek(0, windows::Win32::System::Com::STREAM_SEEK_SET, None) };
    let mut out = vec![0u8; total];
    let mut offset = 0usize;
    while offset < total {
        let mut read = 0u32;
        let hr = unsafe {
            stream.Read(
                out[offset..].as_mut_ptr() as *mut core::ffi::c_void,
                (total - offset) as u32,
                Some(&mut read),
            )
        };
        if hr.is_err() || read == 0 {
            break;
        }
        offset += read as usize;
    }
    out.truncate(offset);
    Ok(out)
}

pub fn encode_crop_png(
    screen: &CapturedScreen,
    rel_x: i32,
    rel_y: i32,
    crop_w: i32,
    crop_h: i32,
) -> Result<Vec<u8>, String> {
    if crop_w <= 0 || crop_h <= 0 {
        return Err("empty crop bounds".to_string());
    }
    let rx = rel_x.clamp(0, screen.width.saturating_sub(1));
    let ry = rel_y.clamp(0, screen.height.saturating_sub(1));
    let cw = crop_w.min(screen.width - rx);
    let ch = crop_h.min(screen.height - ry);
    if cw <= 0 || ch <= 0 {
        return Err("clamped crop empty".to_string());
    }

    let src_stride = (screen.width as usize) * 4;
    let dst_stride = (cw as usize) * 4;
    let mut crop_buf = vec![0u8; dst_stride * (ch as usize)];
    for row in 0..(ch as usize) {
        let src_off = ((ry as usize) + row) * src_stride + (rx as usize) * 4;
        let dst_off = row * dst_stride;
        crop_buf[dst_off..dst_off + dst_stride]
            .copy_from_slice(&screen.bgra_premul[src_off..src_off + dst_stride]);
    }

    encode_bgra_to_png(&crop_buf, cw as u32, ch as u32)
}

pub fn encode_bgra_to_png(bgra: &[u8], width: u32, height: u32) -> Result<Vec<u8>, String> {
    let factory = create_wic_factory()?;
    let stream = create_memory_stream(None)?;
    let encoder = unsafe { factory.CreateEncoder(&GUID_ContainerFormatPng, ptr::null()) }
        .map_err(|e| format!("WIC CreateEncoder failed: {e}"))?;
    unsafe { encoder.Initialize(&stream, WICBitmapEncoderNoCache) }
        .map_err(|e| format!("WIC Encoder::Initialize failed: {e}"))?;

    let mut frame = None;
    let mut props = None;
    unsafe { encoder.CreateNewFrame(&mut frame, &mut props) }
        .map_err(|e| format!("WIC CreateNewFrame failed: {e}"))?;
    let frame = frame.ok_or_else(|| "WIC CreateNewFrame returned null".to_string())?;

    unsafe { frame.Initialize(props.as_ref()) }
        .map_err(|e| format!("WIC Frame::Initialize failed: {e}"))?;
    unsafe { frame.SetSize(width, height) }.map_err(|e| format!("WIC SetSize failed: {e}"))?;
    let mut fmt = GUID_WICPixelFormat32bppBGRA;
    unsafe { frame.SetPixelFormat(&mut fmt) }
        .map_err(|e| format!("WIC SetPixelFormat failed: {e}"))?;

    let stride = width * 4;
    let expected = (stride as usize) * (height as usize);
    if bgra.len() < expected {
        return Err("BGRA buffer too small for PNG encoding".to_string());
    }
    unsafe { frame.WritePixels(height, stride, &bgra[..expected]) }
        .map_err(|e| format!("WIC WritePixels failed: {e}"))?;
    unsafe { frame.Commit() }.map_err(|e| format!("WIC Frame::Commit failed: {e}"))?;
    unsafe { encoder.Commit() }.map_err(|e| format!("WIC Encoder::Commit failed: {e}"))?;

    read_all_stream(&stream)
}

pub fn decode_image_to_premul_bgra(bytes: &[u8]) -> Result<(u32, u32, Vec<u8>), String> {
    let factory = create_wic_factory()?;
    let stream = create_memory_stream(Some(bytes))?;
    let istream: windows::Win32::System::Com::IStream = stream.cast().unwrap();
    let decoder: IWICBitmapDecoder = unsafe {
        factory.CreateDecoderFromStream(&istream, ptr::null(), WICDecodeMetadataCacheOnDemand)
    }
    .map_err(|e| format!("WIC CreateDecoderFromStream failed: {e}"))?;

    let frame = unsafe { decoder.GetFrame(0) }.map_err(|e| format!("WIC GetFrame failed: {e}"))?;
    let mut w = 0u32;
    let mut h = 0u32;
    unsafe { frame.GetSize(&mut w, &mut h) }.map_err(|e| format!("WIC GetSize failed: {e}"))?;

    let converter = unsafe { factory.CreateFormatConverter() }
        .map_err(|e| format!("WIC CreateFormatConverter failed: {e}"))?;
    unsafe {
        converter.Initialize(
            &frame,
            &GUID_WICPixelFormat32bppPBGRA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeMedianCut,
        )
    }
    .map_err(|e| format!("WIC FormatConverter::Initialize failed: {e}"))?;

    let stride = w * 4;
    let mut buf = vec![0u8; (stride as usize) * (h as usize)];
    unsafe { converter.CopyPixels(ptr::null(), stride, &mut buf) }
        .map_err(|e| format!("WIC CopyPixels failed: {e}"))?;

    Ok((w, h, buf))
}

pub fn normalize_to_png(raw_bytes: &[u8]) -> Result<(Vec<u8>, u32, u32), String> {
    let (w, h, pbgra) = decode_image_to_premul_bgra(raw_bytes)?;
    if raw_bytes.len() >= 24
        && raw_bytes[0] == 0x89
        && raw_bytes[1] == 0x50
        && raw_bytes[2] == 0x4E
        && raw_bytes[3] == 0x47
    {
        return Ok((raw_bytes.to_vec(), w, h));
    }

    // Re-encode JPEG/WebP/BMP as straight-alpha PNG.
    let mut bgra = pbgra;
    for px in bgra.chunks_exact_mut(4) {
        let a = px[3];
        if a > 0 && a < 255 {
            let af = a as f32 / 255.0;
            px[0] = ((px[0] as f32 / af).min(255.0)) as u8;
            px[1] = ((px[1] as f32 / af).min(255.0)) as u8;
            px[2] = ((px[2] as f32 / af).min(255.0)) as u8;
        }
    }
    let png = encode_bgra_to_png(&bgra, w, h)?;
    Ok((png, w, h))
}

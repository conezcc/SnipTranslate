use sniptranslate_core::geometry::Rect;
use sniptranslate_core::pixels::Pixels;
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CAPTUREBLT, CreateCompatibleDC, CreateDIBSection,
    DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, ReleaseDC, SRCCOPY, SelectObject,
};

/// Copies a rectangle of the virtual desktop in physical pixels; the process is per-monitor DPI aware.
pub fn capture(rect: Rect) -> Result<Pixels, String> {
    let (width, height) = (rect.width.max(1), rect.height.max(1));
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..Default::default()
        },
        ..Default::default()
    };
    unsafe {
        let screen = GetDC(std::ptr::null_mut());
        let memory = CreateCompatibleDC(screen);
        let mut bits = std::ptr::null_mut();
        let dib = CreateDIBSection(
            memory,
            &info,
            DIB_RGB_COLORS,
            &mut bits,
            std::ptr::null_mut(),
            0,
        );
        let previous = SelectObject(memory, dib);
        BitBlt(
            memory,
            0,
            0,
            width,
            height,
            screen,
            rect.x,
            rect.y,
            SRCCOPY | CAPTUREBLT,
        );
        let bgra = std::slice::from_raw_parts(bits.cast::<u8>(), (width * height * 4) as usize);
        let rgba = bgra
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|&[b, g, r, _]| [r, g, b, 255])
            .collect();
        SelectObject(memory, previous);
        DeleteObject(dib);
        DeleteDC(memory);
        ReleaseDC(std::ptr::null_mut(), screen);
        Ok(Pixels {
            width: width as u32,
            height: height as u32,
            rgba,
        })
    }
}

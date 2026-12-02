//! NV12 helpers: centre-crop + nearest-neighbour scaling and the grey «camera off» picture.

use windows::Win32::Graphics::Gdi::*;
use windows_core::w;

/// Scales `src` (sw×sh NV12) into `dst` (dw×dh NV12), cropping the centre to keep the aspect ratio.
pub fn crop_scale_nv12(src: &[u8], sw: u32, sh: u32, dst: &mut [u8], dw: u32, dh: u32) {
    let (sw, sh, dw, dh) = (sw as usize, sh as usize, dw as usize, dh as usize);
    if src.len() < sw * sh * 3 / 2 || dst.len() < dw * dh * 3 / 2 || sw == 0 || sh == 0 {
        return;
    }
    if sw == dw && sh == dh {
        dst[..dw * dh * 3 / 2].copy_from_slice(&src[..sw * sh * 3 / 2]);
        return;
    }
    // crop rectangle with the destination aspect
    let (cw, ch) = if sw * dh > dw * sh { (sh * dw / dh, sh) } else { (sw, sw * dh / dw) };
    let (cx, cy) = ((sw - cw) / 2 & !1, (sh - ch) / 2 & !1);
    let xmap: Vec<usize> = (0..dw).map(|x| cx + x * cw / dw).collect();
    for y in 0..dh {
        let sy = cy + y * ch / dh;
        let srow = &src[sy * sw..sy * sw + sw];
        let drow = &mut dst[y * dw..y * dw + dw];
        for (d, &sx) in drow.iter_mut().zip(&xmap) {
            *d = srow[sx];
        }
    }
    let (suv, duv) = (sw * sh, dw * dh);
    for y in 0..dh / 2 {
        let sy = (cy + (2 * y) * ch / dh) / 2;
        let srow = &src[suv + sy * sw..suv + sy * sw + sw];
        let drow = &mut dst[duv + y * dw..duv + y * dw + dw];
        for x in 0..dw / 2 {
            let sx = xmap[2 * x] & !1;
            drow[2 * x] = srow[sx];
            drow[2 * x + 1] = srow[sx + 1];
        }
    }
}

/// Grey picture with «Камера телефона выключена» (GDI into a memory DIB; falls back to plain grey).
pub fn off_picture(w: u32, h: u32) -> Vec<u8> {
    let (wu, hu) = (w as usize, h as usize);
    let mut out = vec![128u8; wu * hu * 3 / 2];
    for y in out.iter_mut().take(wu * hu) {
        *y = 70;
    }
    unsafe {
        let dc = CreateCompatibleDC(None);
        if dc.is_invalid() {
            return out;
        }
        let bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w as i32,
                biHeight: -(h as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        if let Ok(bmp) = CreateDIBSection(Some(dc), &bi, DIB_RGB_COLORS, &mut bits, None, 0) {
            let old = SelectObject(dc, bmp.into());
            let font = CreateFontW((h / 16) as i32, 0, 0, 0, FW_SEMIBOLD.0 as i32, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, ANTIALIASED_QUALITY, 0, w!("Segoe UI"));
            let oldf = SelectObject(dc, font.into());
            SetBkMode(dc, TRANSPARENT);
            SetTextColor(dc, windows::Win32::Foundation::COLORREF(0x00FF_FFFF));
            let mut text: Vec<u16> = "Камера телефона выключена".encode_utf16().collect();
            let mut rc = windows::Win32::Foundation::RECT { left: 0, top: 0, right: w as i32, bottom: h as i32 };
            DrawTextW(dc, &mut text, &mut rc, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
            let _ = GdiFlush();
            let px = std::slice::from_raw_parts(bits as *const u8, wu * hu * 4);
            for (i, y) in out.iter_mut().take(wu * hu).enumerate() {
                let lum = px[i * 4 + 1] as u32; // white text on black: any channel
                *y = (70 + lum * (235 - 70) / 255) as u8;
            }
            SelectObject(dc, oldf);
            let _ = DeleteObject(font.into());
            SelectObject(dc, old);
            let _ = DeleteObject(bmp.into());
        }
        let _ = DeleteDC(dc);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_size_is_a_copy() {
        let src: Vec<u8> = (0..(4 * 4 * 3 / 2)).map(|i| i as u8).collect();
        let mut dst = vec![0u8; src.len()];
        crop_scale_nv12(&src, 4, 4, &mut dst, 4, 4);
        assert_eq!(src, dst);
    }

    #[test]
    fn crop_keeps_centre() {
        // 8×4 → 4×4: the centre 4 columns
        let mut src = vec![0u8; 8 * 4 * 3 / 2];
        for y in 0..4 {
            for x in 0..8 {
                src[y * 8 + x] = x as u8;
            }
        }
        let mut dst = vec![0u8; 4 * 4 * 3 / 2];
        crop_scale_nv12(&src, 8, 4, &mut dst, 4, 4);
        assert_eq!(&dst[0..4], &[2, 3, 4, 5]);
    }

    #[test]
    fn off_picture_has_text() {
        let p = off_picture(640, 480);
        assert_eq!(p.len(), 640 * 480 * 3 / 2);
        assert!(p[..640 * 480].iter().any(|&y| y > 150), "text is drawn");
        assert_eq!(p[0], 70);
    }
}

//! Album cover of the current media session (spec 1.2 §8): JPEG up to 480 px, a blurred 48 px copy for the
//! background and an accent colour. Kept in memory only.

/// Cover of one track.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Cover {
    /// fingerprint of the JPEG, part of its address
    pub k: String,
    pub jpeg: Vec<u8>,
    pub blur: Vec<u8>,
    /// "#rrggbb" or empty when the picture has no colour
    pub accent: String,
}

pub const MAX_SIDE: u32 = 480;
/// Side of the copy for the blur and the accent.
pub const SMALL: u32 = 48;
/// Bigger pictures are not decoded.
pub const MAX_SOURCE: u64 = 12 * 1024 * 1024;

/// Size that fits `max` with the same proportions (never enlarges).
pub fn fit(w: u32, h: u32, max: u32) -> (u32, u32) {
    let side = w.max(h).max(1);
    if side <= max {
        return (w.max(1), h.max(1));
    }
    (((w as u64 * max as u64 / side as u64) as u32).max(1), ((h as u64 * max as u64 / side as u64) as u32).max(1))
}

/// Box blur of BGRA pixels, three passes (close to Gaussian), edges repeated.
pub fn blur(px: &mut [u8], w: usize, h: usize, radius: usize) {
    if w == 0 || h == 0 || px.len() < w * h * 4 {
        return;
    }
    let mut pass = |len: usize, lines: usize, at: &dyn Fn(usize, usize) -> usize| {
        let mut line = vec![[0u32; 3]; len];
        for l in 0..lines {
            for (i, v) in line.iter_mut().enumerate() {
                let p = at(l, i);
                *v = [px[p] as u32, px[p + 1] as u32, px[p + 2] as u32];
            }
            for i in 0..len {
                let mut sum = [0u32; 3];
                for k in 0..=2 * radius {
                    let j = (i + k).saturating_sub(radius).min(len - 1);
                    for c in 0..3 {
                        sum[c] += line[j][c];
                    }
                }
                let p = at(l, i);
                for c in 0..3 {
                    px[p + c] = (sum[c] / (2 * radius as u32 + 1)) as u8;
                }
            }
        }
    };
    for _ in 0..3 {
        pass(w, h, &|y, x| (y * w + x) * 4);
        pass(h, w, &|x, y| (y * w + x) * 4);
    }
}

/// The most present vivid hue of BGRA pixels as "#rrggbb"; None for a grey picture.
pub fn accent(px: &[u8]) -> Option<String> {
    let mut bins = [(0f64, 0f64, 0f64, 0f64); 12];
    let mut total = 0f64;
    for p in px.as_chunks::<4>().0 {
        let (b, g, r) = (p[0] as f64, p[1] as f64, p[2] as f64);
        let (max, min) = (r.max(g).max(b), r.min(g).min(b));
        let d = max - min;
        total += 1.0;
        if max < 40.0 || d < 30.0 {
            continue;
        }
        let hue = if max == r {
            ((g - b) / d).rem_euclid(6.0)
        } else if max == g {
            (b - r) / d + 2.0
        } else {
            (r - g) / d + 4.0
        };
        let w = (d / max) * (max / 255.0);
        let bin = &mut bins[((hue * 2.0) as usize).min(11)];
        bin.0 += w;
        bin.1 += r * w;
        bin.2 += g * w;
        bin.3 += b * w;
    }
    let best = bins.iter().max_by(|a, b| a.0.total_cmp(&b.0))?;
    if best.0 < total * 0.01 || best.0 <= 0.0 {
        return None;
    }
    let c = |x: f64| (x / best.0).round().clamp(0.0, 255.0) as u8;
    Some(format!("#{:02x}{:02x}{:02x}", c(best.1), c(best.2), c(best.3)))
}

#[cfg(windows)]
pub use win::{from_stream, from_thumbnail};

#[cfg(windows)]
mod win {
    use super::*;
    use windows::core::Interface;
    use windows::Graphics::Imaging::{BitmapAlphaMode, BitmapDecoder, BitmapEncoder, BitmapInterpolationMode, BitmapPixelFormat, BitmapTransform, ColorManagementMode, ExifOrientationMode};
    use windows::Storage::Streams::{DataReader, IRandomAccessStream, IRandomAccessStreamReference, InMemoryRandomAccessStream};

    fn pixels(dec: &BitmapDecoder, w: u32, h: u32) -> windows::core::Result<Vec<u8>> {
        let t = BitmapTransform::new()?;
        t.SetScaledWidth(w)?;
        t.SetScaledHeight(h)?;
        t.SetInterpolationMode(BitmapInterpolationMode::Fant)?;
        let d = dec
            .GetPixelDataTransformedAsync(BitmapPixelFormat::Bgra8, BitmapAlphaMode::Ignore, &t, ExifOrientationMode::IgnoreExifOrientation, ColorManagementMode::DoNotColorManage)?
            .join()?
            .DetachPixelData()?;
        Ok(d.to_vec())
    }

    fn jpeg(px: &[u8], w: u32, h: u32) -> windows::core::Result<Vec<u8>> {
        let out = InMemoryRandomAccessStream::new()?;
        let enc = BitmapEncoder::CreateAsync(BitmapEncoder::JpegEncoderId()?, &out)?.join()?;
        enc.SetPixelData(BitmapPixelFormat::Bgra8, BitmapAlphaMode::Ignore, w, h, 96.0, 96.0, px)?;
        enc.FlushAsync()?.join()?;
        let out: IRandomAccessStream = out.cast()?;
        let size = out.Size()? as u32;
        let reader = DataReader::CreateDataReader(&out.GetInputStreamAt(0)?)?;
        reader.LoadAsync(size)?.join()?;
        let mut buf = vec![0u8; size as usize];
        reader.ReadBytes(&mut buf)?;
        Ok(buf)
    }

    pub fn from_stream(stream: &IRandomAccessStream) -> windows::core::Result<Option<Cover>> {
        if stream.Size()? == 0 || stream.Size()? > MAX_SOURCE {
            return Ok(None);
        }
        let dec = BitmapDecoder::CreateAsync(stream)?.join()?;
        let (w, h) = (dec.PixelWidth()?, dec.PixelHeight()?);
        if w == 0 || h == 0 || w > 8192 || h > 8192 {
            return Ok(None);
        }
        let (bw, bh) = fit(w, h, MAX_SIDE);
        let big = jpeg(&pixels(&dec, bw, bh)?, bw, bh)?;
        let (sw, sh) = (SMALL, SMALL);
        let mut small = pixels(&dec, sw, sh)?;
        let accent = accent(&small).unwrap_or_default();
        blur(&mut small, sw as usize, sh as usize, 4);
        let blurred = jpeg(&small, sw, sh)?;
        let k = format!("{:08x}", crate::util::fnv1a(&big));
        Ok(Some(Cover { k, jpeg: big, blur: blurred, accent }))
    }

    pub fn from_thumbnail(r: &IRandomAccessStreamReference) -> windows::core::Result<Option<Cover>> {
        let s: IRandomAccessStream = r.OpenReadAsync()?.join()?.cast()?;
        from_stream(&s)
    }
}

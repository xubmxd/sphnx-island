// Shared low-memory image decoding for wallpaper thumbnails and album art.
//
// A 4K image fully decoded is ~33 MB of RGBA (more while decoding). So:
//   * JPEG: DCT-domain downscale (1/2, 1/4, 1/8) while decoding: buffers stay ~1 MB.
//   * PNG : stream row by row and box-average into a thumbnail-sized buffer: ~1 MB.
//   * other formats: normal decode (fallback).
// The format is sniffed from the file header, not the extension (JPEGs named .png exist).

#[derive(PartialEq)]
enum Kind {
    Jpeg,
    Png,
    Other,
}

fn sniff(path: &str) -> Kind {
    use std::io::Read;
    let mut b = [0u8; 8];
    let Ok(mut f) = std::fs::File::open(path) else {
        return Kind::Other;
    };
    if f.read_exact(&mut b).is_err() {
        return Kind::Other;
    }
    if b[0] == 0xFF && b[1] == 0xD8 && b[2] == 0xFF {
        Kind::Jpeg
    } else if b == [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A] {
        Kind::Png
    } else {
        Kind::Other
    }
}

fn finish_thumb(img: image::DynamicImage, tw: u32, th: u32) -> Vec<u8> {
    use image::imageops::FilterType;
    img.resize_to_fill(tw, th, FilterType::Triangle)
        .to_rgba8()
        .into_raw()
}

fn decode_jpeg_scaled(path: &str, tw: u32, th: u32) -> Option<Vec<u8>> {
    use std::io::BufReader;
    let f = std::fs::File::open(path).ok()?;
    let mut dec = jpeg_decoder::Decoder::new(BufReader::new(f));
    // Ask for 2x the thumbnail so the final resize has real detail to work with.
    let (w, h) = dec
        .scale((tw * 2).min(65535) as u16, (th * 2).min(65535) as u16)
        .ok()?;
    let fmt = dec.info()?.pixel_format;
    let px = dec.decode().ok()?;
    let (w, h) = (w as u32, h as u32);
    let img = match fmt {
        jpeg_decoder::PixelFormat::RGB24 => {
            image::DynamicImage::ImageRgb8(image::RgbImage::from_raw(w, h, px)?)
        }
        jpeg_decoder::PixelFormat::L8 => {
            image::DynamicImage::ImageLuma8(image::GrayImage::from_raw(w, h, px)?)
        }
        _ => return None,
    };
    Some(finish_thumb(img, tw, th))
}

fn decode_png_stream(path: &str, tw: u32, th: u32) -> Option<Vec<u8>> {
    use std::io::BufReader;
    let f = std::fs::File::open(path).ok()?;
    let mut dec = png::Decoder::new(BufReader::new(f));
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = dec.read_info().ok()?;
    let (w, h) = {
        let i = reader.info();
        (i.width as usize, i.height as usize)
    };
    if w == 0 || h == 0 {
        return None;
    }
    let (ct, _) = reader.output_color_type();
    let ch = match ct {
        png::ColorType::Grayscale => 1,
        png::ColorType::GrayscaleAlpha => 2,
        png::ColorType::Rgb => 3,
        png::ColorType::Rgba => 4,
        _ => return None,
    };
    // intermediate size: covers the thumbnail, never larger than the source
    let f = (tw as f32 / w as f32).max(th as f32 / h as f32).min(1.0);
    let iw = ((w as f32 * f).ceil() as usize).max(1);
    let ih = ((h as f32 * f).ceil() as usize).max(1);
    let mut sums = vec![0u32; iw * ih * 4];
    let mut cnt = vec![0u32; iw * ih];
    for y in 0..h {
        let row = match reader.next_row() {
            Ok(Some(r)) => r,
            _ => return None,
        };
        let data = row.data();
        let dy = (y * ih / h).min(ih - 1);
        for x in 0..w {
            let dx = (x * iw / w).min(iw - 1);
            let i = dy * iw + dx;
            let p = &data[x * ch..x * ch + ch];
            let (r, g, b, a) = match ch {
                1 => (p[0], p[0], p[0], 255),
                2 => (p[0], p[0], p[0], p[1]),
                3 => (p[0], p[1], p[2], 255),
                _ => (p[0], p[1], p[2], p[3]),
            };
            let o = i * 4;
            sums[o] += r as u32;
            sums[o + 1] += g as u32;
            sums[o + 2] += b as u32;
            sums[o + 3] += a as u32;
            cnt[i] += 1;
        }
    }
    let mut buf = vec![0u8; iw * ih * 4];
    for i in 0..iw * ih {
        let c = cnt[i].max(1);
        for k in 0..4 {
            buf[i * 4 + k] = (sums[i * 4 + k] / c) as u8;
        }
    }
    drop(sums);
    drop(cnt);
    let img = image::RgbaImage::from_raw(iw as u32, ih as u32, buf)?;
    Some(finish_thumb(image::DynamicImage::ImageRgba8(img), tw, th))
}

fn decode_generic(path: &str, tw: u32, th: u32) -> Option<Vec<u8>> {
    let img = image::ImageReader::open(path)
        .ok()?
        .with_guessed_format()
        .ok()?
        .decode()
        .ok()?;
    Some(finish_thumb(img, tw, th))
}

/// Decode `path` into a `tw` x `th` RGBA8 (straight alpha) cover-cropped thumbnail.
/// Returns None when the file is missing or not an image.
pub fn decode_cover(path: &str, tw: u32, th: u32) -> Option<Vec<u8>> {
    let fast = match sniff(path) {
        Kind::Jpeg => decode_jpeg_scaled(path, tw, th),
        Kind::Png => decode_png_stream(path, tw, th),
        Kind::Other => None,
    };
    let out = fast.or_else(|| decode_generic(path, tw, th));
    // hand big transient buffers back to the OS right away
    crate::sys::malloc_trim();
    out
}

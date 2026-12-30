//! Decode the saved master a row at a time. Keep just the display pixels and
//! three scanlines, even when a small preview uses a large wallpaper.
use super::*;
use std::io::BufReader;

const INVALID: &str = "Gambar latar rusak. Pilih gambar lagi.";

pub(super) fn read_cached(
    path: &Path,
    viewport: [usize; 2],
) -> Result<(ColorImage, [usize; 2]), String> {
    let file = fs::File::open(path).map_err(|_| "Gambar tidak bisa dibuka. Pilih gambar lagi.")?;
    let info = file.metadata().map_err(|e| e.to_string())?;
    if !info.is_file() || info.len() > 32 * 1024 * 1024 {
        return Err("Pilih file gambar berukuran maksimal 32 MB.".into());
    }
    let mut decoder = png::Decoder::new_with_limits(
        BufReader::new(file),
        png::Limits {
            bytes: 64 * 1024 * 1024,
        },
    );
    decoder.set_ignore_text_chunk(true);
    decoder.set_ignore_iccp_chunk(true);
    let header = decoder.read_header_info().map_err(|_| INVALID)?;
    if header.width > 1440
        || header.height > 960
        || header.interlaced
        || header.color_type != png::ColorType::Rgba
        || header.bit_depth != png::BitDepth::Eight
    {
        // Older files may differ from the app's current, orientation-corrected
        // RGBA cache. Reuse the bounded importer without writing a replacement.
        drop(decoder);
        return read_image(path, None).map(|image| fit(image, viewport));
    }
    let source = [header.width as usize, header.height as usize];
    let mut reader = decoder.read_info().map_err(|_| INVALID)?;
    if reader.info().animation_control.is_some() {
        return Err(INVALID.into());
    }
    let image = sample(source, target_size(source, viewport), |row| {
        let pixels = reader.next_row().map_err(|_| INVALID)?.ok_or(INVALID)?;
        if pixels.data().len() != row.len() * 4 {
            return Err(INVALID);
        }
        for (dst, p) in row.iter_mut().zip(pixels.data().chunks_exact(4)) {
            *dst = Color32::from_rgba_unmultiplied(p[0], p[1], p[2], p[3]);
        }
        Ok(())
    })?;
    reader.finish().map_err(|_| INVALID)?;
    Ok((image, source))
}

pub(super) fn fit(image: ColorImage, viewport: [usize; 2]) -> (ColorImage, [usize; 2]) {
    let source = image.size;
    let size = target_size(source, viewport);
    if source == size {
        return (image, source);
    }
    let mut rows = image.pixels.chunks_exact(source[0]);
    let output = sample(source, size, |row| {
        row.copy_from_slice(rows.next().expect("one row per source scanline"));
        Ok::<_, std::convert::Infallible>(())
    })
    .unwrap();
    (output, source)
}

// Integer overlap between an output pixel and each covered source pixel.
// Weights sum to src, including fractional scale factors such as 1440 -> 1040.
fn weights(i: usize, src: usize, dst: usize) -> impl Iterator<Item = (usize, u32)> {
    let start = i * src;
    let end = start + src;
    (start / dst..end.div_ceil(dst)).map(move |p| {
        let overlap = end.min((p + 1) * dst) - start.max(p * dst);
        (p, overlap as u32)
    })
}

fn sample<E>(
    source: [usize; 2],
    size: [usize; 2],
    mut read: impl FnMut(&mut [Color32]) -> Result<(), E>,
) -> Result<ColorImage, E> {
    let [sw, sh] = source;
    let [w, h] = size;
    let mut out = ColorImage::new(size, Color32::TRANSPARENT);
    if source == size {
        for row in out.pixels.chunks_exact_mut(w) {
            read(row)?;
        }
        return Ok(out);
    }
    // Premultiplied color prevents hidden RGB from bleeding into transparent
    // edges. At most 1440 * 960 * 255 per channel, safely below u32::MAX.
    let area = (sw * sh) as u32;
    let mut raw = vec![Color32::TRANSPARENT; sw];
    let mut horizontal = vec![[0u32; 4]; w];
    let mut sums = vec![[0u32; 4]; w];
    let mut last = None;
    for (y, row) in out.pixels.chunks_exact_mut(w).enumerate() {
        sums.fill([0; 4]);
        for (sy, wy) in weights(y, sh, h) {
            // Adjacent destination rows can share one source scanline.
            if last != Some(sy) {
                read(&mut raw)?;
                last = Some(sy);
                for (x, value) in horizontal.iter_mut().enumerate() {
                    *value = [0; 4];
                    for (sx, wx) in weights(x, sw, w) {
                        for (channel, v) in value.iter_mut().zip(raw[sx].to_array()) {
                            *channel += u32::from(v) * wx;
                        }
                    }
                }
            }
            for (sum, values) in sums.iter_mut().zip(&horizontal) {
                for c in 0..4 {
                    sum[c] += values[c] * wy;
                }
            }
        }
        for (pixel, sum) in row.iter_mut().zip(&sums) {
            let [r, g, b, a] = sum.map(|v| ((v + area / 2) / area) as u8);
            *pixel = Color32::from_rgba_premultiplied(r, g, b, a);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_png() -> PathBuf {
        std::env::temp_dir().join(format!("agadev-wallpaper-{}.png", rand::random::<u64>()))
    }

    #[test]
    fn streaming_matches_import_at_native_and_reduced_sizes_without_touching_master() {
        let path = temp_png();
        let png = image::RgbaImage::from_fn(1440, 810, |x, y| {
            image::Rgba([x as u8, y as u8, 75, (y % 256) as u8])
        });
        png.save(&path).unwrap();
        let original = fs::read(&path).unwrap();
        let full = ColorImage::from_rgba_unmultiplied([1440, 810], png.as_raw());
        let (small, source) = read_cached(&path, [640, 360]).unwrap();
        assert_eq!(source, full.size);
        assert!(small.width() < source[0] && small.height() < source[1]);
        assert!(small == fit(full.clone(), [640, 360]).0);
        let (restored, source) = read_cached(&path, [usize::MAX; 2]).unwrap();
        assert_eq!(source, full.size);
        assert!(restored == full);
        assert_eq!(fs::read(&path).unwrap(), original);
        fs::remove_file(&path).unwrap();
        assert!(read_cached(&path, [640, 360]).is_err());
    }

    #[test]
    fn area_weights_share_fractional_edges_and_ignore_invisible_color() {
        let source = ColorImage::from_rgba_unmultiplied(
            [3, 1],
            &[255, 0, 0, 255, 0, 255, 0, 0, 0, 0, 255, 255],
        );
        let output = sample([3, 1], [2, 1], |row| {
            row.copy_from_slice(&source.pixels);
            Ok::<_, ()>(())
        })
        .unwrap();
        assert_eq!(output.pixels[0].to_array(), [170, 0, 0, 170]);
        assert_eq!(output.pixels[1].to_array(), [0, 0, 170, 170]);
        for (w, h) in [(1, 1), (13, 21), (77, 53), (77, 1), (1, 53)] {
            let mut rows = 0;
            let scaled = sample([77, 53], [w, h], |row| {
                rows += 1;
                row.fill(Color32::WHITE);
                Ok::<_, ()>(())
            })
            .unwrap();
            assert_eq!(rows, 53);
            assert!(scaled.pixels.iter().all(|p| *p == Color32::WHITE));
        }
    }

    #[test]
    fn truncated_master_is_rejected_and_legacy_rgb_still_loads() {
        let path = temp_png();
        image::RgbImage::from_pixel(10, 5, image::Rgb([1, 2, 3]))
            .save(&path)
            .unwrap();
        let (image, size) = read_cached(&path, [100, 100]).unwrap();
        assert_eq!(size, [10, 5]);
        assert_eq!(image.pixels[0], Color32::from_rgb(1, 2, 3));
        image::RgbaImage::new(100, 100).save(&path).unwrap();
        let bytes = fs::read(&path).unwrap();
        fs::write(&path, &bytes[..bytes.len() - 10]).unwrap();
        assert!(read_cached(&path, [50, 50]).is_err());
        fs::write(&path, b"invalid").unwrap();
        assert!(read_cached(&path, [50, 50]).is_err());
        fs::remove_file(path).unwrap();
    }
}

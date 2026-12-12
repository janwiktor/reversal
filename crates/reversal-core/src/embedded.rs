// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0. If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The preview a camera embeds in a raw file, made small enough for a list of frames. It shows
//! the scan as the camera rendered it: a negative. Reading it takes milliseconds, where
//! decoding the scan takes seconds.

use crate::image::Rgb32;

/// Width, height and 8-bit RGB pixels.
pub type Rgb8 = (usize, usize, Vec<u8>);

/// The most memory a decoded preview may take.
const MAX_DECODED_BYTES: usize = 64 << 20;

/// The most pixels a preview may say it has: more than any camera's scan. A JPEG's header can
/// claim 65535 pixels each way whatever the file's size, and decoding goes by the claim.
const MAX_PIXELS: usize = 200_000_000;

/// The same for a progressive JPEG, which is held whole in memory, at six bytes a pixel, before
/// it can be made smaller. Cameras store baseline previews, so little is lost by the lower limit.
const MAX_PROGRESSIVE_PIXELS: usize = 16_000_000;

/// Whether a JPEG that says it's this large is decoded at all.
fn worth_decoding(width: u16, height: u16, progressive: bool) -> bool {
    let pixels = usize::from(width) * usize::from(height);
    let most = if progressive {
        MAX_PROGRESSIVE_PIXELS
    } else {
        MAX_PIXELS
    };
    (1..=most).contains(&pixels)
}

/// A JPEG preview with its long side at most `long_side` pixels, turned the way its EXIF
/// says it's seen. `None` for what isn't a JPEG this can show: a broken one, CMYK, or one
/// that claims a size no preview has.
pub fn from_jpeg(jpeg: &[u8], long_side: usize) -> Option<Rgb8> {
    let mut decoder = jpeg_decoder::Decoder::new(jpeg);
    // The size is checked on the header, before anything is decoded: the decoder's own limit
    // below only counts what it hands back, after the work and the memory were spent.
    decoder.read_info().ok()?;
    let claimed = decoder.info()?;
    let progressive = claimed.coding_process == jpeg_decoder::CodingProcess::DctProgressive;
    if !worth_decoding(claimed.width, claimed.height, progressive) {
        return None;
    }
    decoder.set_max_decoding_buffer_size(MAX_DECODED_BYTES);
    // Decoded at an eighth, a quarter or half the size where that's still large enough: a
    // preview can be as large as the scan, and only a few hundred pixels are wanted.
    let side = u16::try_from(long_side).ok()?;
    let (width, height) = decoder.scale(side, side).ok()?;
    let pixels = decoder.decode().ok()?;
    let rgb = match decoder.info()?.pixel_format {
        jpeg_decoder::PixelFormat::RGB24 => pixels,
        jpeg_decoder::PixelFormat::L8 => pixels.iter().flat_map(|&v| [v; 3]).collect(),
        _ => return None,
    };
    let orientation = decoder.exif_data().and_then(exif_orientation).unwrap_or(1);
    small(
        usize::from(width),
        usize::from(height),
        &rgb,
        long_side,
        orientation,
    )
}

/// An 8-bit RGB preview with its long side at most `long_side` pixels, turned as EXIF
/// `orientation` says it's seen: plain pixels carry no orientation of their own, so it's the
/// one of the file they came from.
pub fn from_rgb8(
    width: usize,
    height: usize,
    rgb: &[u8],
    long_side: usize,
    orientation: u16,
) -> Option<Rgb8> {
    small(width, height, rgb, long_side, orientation)
}

/// The image made small, then turned as EXIF `orientation` says it's seen.
fn small(
    width: usize,
    height: usize,
    rgb: &[u8],
    long_side: usize,
    orientation: u16,
) -> Option<Rgb8> {
    if width == 0 || height == 0 || rgb.len() != width * height * 3 {
        return None;
    }
    // Averaged as stored, without undoing the gamma: close enough at this size.
    let image = Rgb32 {
        width,
        height,
        data: rgb.iter().map(|&v| f32::from(v) / 255.0).collect(),
    }
    .fit(long_side);
    // EXIF's eight orientations, each as a mirror and then quarter turns clockwise.
    let (mirror, quarter_turns) = match orientation {
        2 => (true, 0),
        3 => (false, 2),
        4 => (true, 2),
        5 => (true, 3),
        6 => (false, 1),
        7 => (true, 1),
        8 => (false, 3),
        _ => (false, 0),
    };
    let image = if mirror { image.flip_h() } else { image };
    let image = image.rotate_cw(quarter_turns);
    let rgb = image.data.iter().map(|v| (v * 255.0 + 0.5) as u8).collect();
    Some((image.width, image.height, rgb))
}

/// The Orientation tag of an EXIF block that starts at its TIFF header: 1 to 8.
fn exif_orientation(exif: &[u8]) -> Option<u16> {
    let little = match exif.get(..4)? {
        b"II*\0" => true,
        b"MM\0*" => false,
        _ => return None,
    };
    let u16_at = |at: usize| {
        let bytes: [u8; 2] = exif.get(at..at.checked_add(2)?)?.try_into().ok()?;
        Some(if little {
            u16::from_le_bytes(bytes)
        } else {
            u16::from_be_bytes(bytes)
        })
    };
    let u32_at = |at: usize| {
        let bytes: [u8; 4] = exif.get(at..at.checked_add(4)?)?.try_into().ok()?;
        Some(if little {
            u32::from_le_bytes(bytes)
        } else {
            u32::from_be_bytes(bytes)
        })
    };
    let ifd = u32_at(4)? as usize;
    for i in 0..usize::from(u16_at(ifd)?) {
        let entry = ifd.checked_add(2 + 12 * i)?;
        // Orientation: one SHORT, held in the entry itself.
        if u16_at(entry)? == 0x0112 && u16_at(entry + 2)? == 3 && u32_at(entry + 4)? == 1 {
            return u16_at(entry + 8).filter(|o| (1..=8).contains(o));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render;

    /// A picture whose four corners differ, so every turn and mirror tells apart: red top
    /// left, green top right, blue bottom left, white bottom right.
    fn corners(width: usize, height: usize) -> Vec<u8> {
        let mut rgb = Vec::with_capacity(width * height * 3);
        for y in 0..height {
            for x in 0..width {
                rgb.extend_from_slice(match (x < width / 2, y < height / 2) {
                    (true, true) => &[255, 0, 0],
                    (false, true) => &[0, 255, 0],
                    (true, false) => &[0, 0, 255],
                    (false, false) => &[255, 255, 255],
                });
            }
        }
        rgb
    }

    /// The color nearest each corner of a preview: R, G, B or W, from the top left, then top
    /// right, bottom left and bottom right.
    fn corner_colors((width, height, rgb): &Rgb8) -> String {
        let at = |x: usize, y: usize| {
            let px = &rgb[(y * width + x) * 3..][..3];
            match (px[0] > 128, px[1] > 128, px[2] > 128) {
                (true, false, false) => 'R',
                (false, true, false) => 'G',
                (false, false, true) => 'B',
                (true, true, true) => 'W',
                _ => '?',
            }
        };
        let (right, bottom) = (width - 2, height - 2);
        [at(1, 1), at(right, 1), at(1, bottom), at(right, bottom)]
            .iter()
            .collect()
    }

    /// A JPEG with an EXIF block that gives its orientation, in either byte order.
    fn jpeg_seen(orientation: u16, little: bool, width: usize, height: usize) -> Vec<u8> {
        let jpeg = render::jpeg(&corners(width, height), width, height, 95);
        let short = |v: u16| {
            if little {
                v.to_le_bytes()
            } else {
                v.to_be_bytes()
            }
        };
        let long = |v: u32| {
            if little {
                v.to_le_bytes()
            } else {
                v.to_be_bytes()
            }
        };
        let mut tiff = if little { b"II*\0" } else { b"MM\0*" }.to_vec();
        tiff.extend_from_slice(&long(8)); // the IFD follows the header
        tiff.extend_from_slice(&short(1)); // one entry
        tiff.extend_from_slice(&short(0x0112));
        tiff.extend_from_slice(&short(3));
        tiff.extend_from_slice(&long(1));
        tiff.extend_from_slice(&short(orientation));
        tiff.extend_from_slice(&[0; 2]);
        tiff.extend_from_slice(&long(0)); // no next IFD
        let mut out = jpeg[..2].to_vec(); // start of image
        out.extend_from_slice(&[0xff, 0xe1]); // APP1
        out.extend_from_slice(&((2 + 6 + tiff.len()) as u16).to_be_bytes());
        out.extend_from_slice(b"Exif\0\0");
        out.extend_from_slice(&tiff);
        out.extend_from_slice(&jpeg[2..]);
        out
    }

    #[test]
    fn a_preview_is_made_small_and_keeps_its_picture() {
        let jpeg = render::jpeg(&corners(1200, 800), 1200, 800, 95);
        let preview = from_jpeg(&jpeg, 256).unwrap();
        // Decoded at a quarter, then halved: no larger than asked, and not much smaller.
        assert_eq!((preview.0, preview.1), (150, 100));
        assert_eq!(corner_colors(&preview), "RGBW");
        // One that's already small stays as it is.
        let jpeg = render::jpeg(&corners(160, 120), 160, 120, 95);
        let preview = from_jpeg(&jpeg, 256).unwrap();
        assert_eq!((preview.0, preview.1), (160, 120));
    }

    #[test]
    fn a_preview_is_turned_the_way_its_exif_says_its_seen() {
        // Where each corner of the stored picture ends up, for EXIF's eight orientations.
        let seen = [
            (1, "RGBW"),
            (2, "GRWB"),
            (3, "WBGR"),
            (4, "BWRG"),
            (5, "RBGW"),
            (6, "BRWG"),
            (7, "WGBR"),
            (8, "GWRB"),
        ];
        for (orientation, corners) in seen {
            for little in [true, false] {
                let preview = from_jpeg(&jpeg_seen(orientation, little, 64, 48), 256).unwrap();
                assert_eq!(
                    corner_colors(&preview),
                    corners,
                    "orientation {orientation}"
                );
                let turned = orientation >= 5;
                let size = if turned { (48, 64) } else { (64, 48) };
                assert_eq!((preview.0, preview.1), size, "orientation {orientation}");
            }
        }
        // A number EXIF doesn't define leaves the picture as stored.
        let preview = from_jpeg(&jpeg_seen(9, true, 64, 48), 256).unwrap();
        assert_eq!(corner_colors(&preview), "RGBW");
    }

    #[test]
    fn what_isnt_a_readable_preview_gives_none() {
        assert_eq!(from_jpeg(b"not a jpeg", 256), None);
        let jpeg = render::jpeg(&corners(64, 48), 64, 48, 95);
        assert_eq!(from_jpeg(&jpeg[..jpeg.len() / 2], 256), None);
        assert_eq!(from_rgb8(4, 4, &[0; 10], 256, 1), None);
        assert_eq!(from_rgb8(0, 4, &[], 256, 1), None);
        // EXIF cut short, or pointing past its end, is no orientation, not a failure.
        assert_eq!(exif_orientation(b"II*\0"), None);
        assert_eq!(exif_orientation(b"II*\0\xff\xff\xff\xff"), None);
        assert_eq!(exif_orientation(b"MM\0*\0\0\0\x08\0\x05"), None);
    }

    #[test]
    fn a_bitmap_preview_is_made_small_and_turned_too() {
        let preview = from_rgb8(600, 400, &corners(600, 400), 256, 1).unwrap();
        assert_eq!((preview.0, preview.1), (200, 133));
        assert_eq!(corner_colors(&preview), "RGBW");
        let preview = from_rgb8(600, 400, &corners(600, 400), 256, 6).unwrap();
        assert_eq!((preview.0, preview.1), (133, 200));
        assert_eq!(corner_colors(&preview), "BRWG");
    }

    #[test]
    fn a_jpeg_that_claims_a_size_no_preview_has_isnt_decoded() {
        // A camera's largest scans pass, as baseline JPEGs.
        assert!(worth_decoding(14204, 10652, false));
        assert!(!worth_decoding(65535, 65535, false));
        assert!(!worth_decoding(0, 48, false));
        // A progressive one is held whole before it's made smaller, so it has to be smaller.
        assert!(worth_decoding(4000, 3000, true));
        assert!(!worth_decoding(8192, 8192, true));
        // A small file whose header says 65535 each way: the frame header's height and
        // width follow its marker, length and precision.
        let mut jpeg = render::jpeg(&corners(64, 48), 64, 48, 95);
        let frame = jpeg.windows(2).position(|w| w == [0xff, 0xc0]).unwrap();
        jpeg[frame + 5..frame + 9].copy_from_slice(&[0xff; 4]);
        assert_eq!(from_jpeg(&jpeg, 256), None);
    }
}

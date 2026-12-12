// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0. If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Reads the preview embedded in a raw file through LibRaw. The file is written by the test:
//! a small Bayer DNG with a preview in a second IFD, as cameras store one: a JPEG, or plain
//! pixels.
#![cfg(feature = "libraw")]

use std::path::{Path, PathBuf};
use std::time::Duration;

use reversal_core::decode::{decode, embedded_preview, NoPreview};
use reversal_core::embedded::Rgb8;
use reversal_core::render;

/// The raw image: small, since only its size and the way it's turned are checked.
const RAW_WIDTH: usize = 64;
const RAW_HEIGHT: usize = 48;
/// The preview: larger than the thumbnail asked for, so it has to be made smaller.
const PREVIEW_WIDTH: usize = 320;
const PREVIEW_HEIGHT: usize = 240;
const LONG_SIDE: usize = 256;

/// A picture whose corners differ, so a turn shows: red top left, green top right, blue
/// bottom left, white bottom right.
fn corners() -> Vec<u8> {
    let mut rgb = Vec::with_capacity(PREVIEW_WIDTH * PREVIEW_HEIGHT * 3);
    for y in 0..PREVIEW_HEIGHT {
        for x in 0..PREVIEW_WIDTH {
            rgb.extend_from_slice(match (x < PREVIEW_WIDTH / 2, y < PREVIEW_HEIGHT / 2) {
                (true, true) => &[255, 0, 0],
                (false, true) => &[0, 255, 0],
                (true, false) => &[0, 0, 255],
                (false, false) => &[255, 255, 255],
            });
        }
    }
    rgb
}

/// The color nearest each corner: top left, top right, bottom left, bottom right.
fn corner_colors(width: usize, height: usize, rgb: &[u8]) -> String {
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

type Tag = (u16, u16, u32, Vec<u8>);

fn shorts(id: u16, values: &[u16]) -> Tag {
    let bytes = values.iter().flat_map(|v| v.to_le_bytes()).collect();
    (id, 3, values.len() as u32, bytes)
}

fn long(id: u16, value: usize) -> Tag {
    (id, 4, 1, (value as u32).to_le_bytes().to_vec())
}

fn bytes(id: u16, values: &[u8]) -> Tag {
    (id, 1, values.len() as u32, values.to_vec())
}

fn ascii(id: u16, text: &str) -> Tag {
    let value = [text.as_bytes(), &[0]].concat();
    (id, 2, value.len() as u32, value)
}

/// One IFD that starts at `offset`, with the values too long for its entries right after it,
/// and the offset of the IFD that follows, or 0.
fn ifd(tags: &mut [Tag], offset: usize, next: usize) -> Vec<u8> {
    tags.sort_by_key(|t| t.0);
    let mut values_offset = offset + 2 + 12 * tags.len() + 4;
    let mut out = (tags.len() as u16).to_le_bytes().to_vec();
    let mut values = Vec::new();
    for (id, kind, count, value) in tags.iter() {
        out.extend_from_slice(&id.to_le_bytes());
        out.extend_from_slice(&kind.to_le_bytes());
        out.extend_from_slice(&count.to_le_bytes());
        if value.len() <= 4 {
            let mut inline = value.clone();
            inline.resize(4, 0);
            out.extend_from_slice(&inline);
        } else {
            out.extend_from_slice(&(values_offset as u32).to_le_bytes());
            values.extend_from_slice(value);
            values.resize(values.len() + value.len() % 2, 0);
            values_offset += value.len() + value.len() % 2;
        }
    }
    out.extend_from_slice(&(next as u32).to_le_bytes());
    out.extend_from_slice(&values);
    out.resize(out.len() + out.len() % 2, 0);
    out
}

/// How a test file stores its preview of the corners picture.
#[derive(Clone, Copy, PartialEq)]
enum Preview {
    None,
    Jpeg,
    Pixels,
}

/// A Bayer DNG that the camera held as `orientation` says, in EXIF's numbers, with a preview
/// of the corners picture stored as `stored` says.
fn raw_dng(orientation: u16, stored: Preview) -> Vec<u8> {
    let raw: Vec<u8> = (0..RAW_WIDTH * RAW_HEIGHT)
        .flat_map(|i| (1000 + (i % 500) as u16).to_le_bytes())
        .collect();
    let with_preview = stored != Preview::None;
    let mut jpeg = match stored {
        Preview::Pixels => corners(),
        _ => render::jpeg(&corners(), PREVIEW_WIDTH, PREVIEW_HEIGHT, 95),
    };
    // Compression and PhotometricInterpretation: JPEG as YCbCr, or none as RGB.
    let (compression, photometric) = match stored {
        Preview::Pixels => (1, 2),
        _ => (7, 6),
    };
    let jpeg_len = jpeg.len();
    jpeg.resize(jpeg_len + jpeg_len % 2, 0);
    let (raw_offset, jpeg_offset) = (8, 8 + raw.len());
    let main_offset = jpeg_offset + jpeg.len();
    let mut main = vec![
        long(254, 0), // NewSubfileType: main image
        shorts(256, &[RAW_WIDTH as u16]),
        shorts(257, &[RAW_HEIGHT as u16]),
        shorts(258, &[16]),    // BitsPerSample
        shorts(259, &[1]),     // Compression: none
        shorts(262, &[32803]), // PhotometricInterpretation: CFA
        ascii(271, "Reversal"),
        ascii(272, "Test Sensor"),
        long(273, raw_offset), // StripOffsets
        shorts(274, &[orientation]),
        shorts(277, &[1]), // SamplesPerPixel
        long(278, RAW_HEIGHT),
        long(279, raw.len()),
        shorts(284, &[1]),                    // PlanarConfiguration
        shorts(33421, &[2, 2]),               // CFARepeatPatternDim
        bytes(33422, &[0, 1, 1, 2]),          // CFAPattern: RGGB
        bytes(50706, &[1, 4, 0, 0]),          // DNGVersion
        bytes(50707, &[1, 1, 0, 0]),          // DNGBackwardVersion
        ascii(50708, "Reversal Test Sensor"), // UniqueCameraModel
        shorts(50714, &[256]),                // BlackLevel
        shorts(50717, &[16383]),              // WhiteLevel
    ];
    let mut preview = vec![
        long(254, 1), // NewSubfileType: a reduced image
        shorts(256, &[PREVIEW_WIDTH as u16]),
        shorts(257, &[PREVIEW_HEIGHT as u16]),
        shorts(258, &[8, 8, 8]),
        shorts(259, &[compression]),
        shorts(262, &[photometric]),
        long(273, jpeg_offset),
        shorts(277, &[3]),
        long(278, PREVIEW_HEIGHT),
        long(279, jpeg_len),
    ];
    // The preview's IFD follows the main one, whose length doesn't depend on where it points.
    let preview_offset = main_offset + ifd(&mut main, main_offset, 0).len();
    let next = if with_preview { preview_offset } else { 0 };
    let mut file = b"II*\0".to_vec();
    file.extend_from_slice(&(main_offset as u32).to_le_bytes());
    file.extend_from_slice(&raw);
    file.extend_from_slice(&jpeg);
    file.extend_from_slice(&ifd(&mut main, main_offset, next));
    if with_preview {
        file.extend_from_slice(&ifd(&mut preview, preview_offset, 0));
    }
    file
}

/// A folder of its own for one test, removed when the test ends.
struct TempDir(PathBuf);

impl TempDir {
    fn new(test: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("reversal-{test}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        TempDir(dir)
    }

    fn write(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.0.join(name);
        std::fs::write(&path, bytes).unwrap();
        path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The preview, once no scan is decoding: the tests run side by side, and a preview doesn't
/// wait for a decode, it says it's busy.
fn preview(path: &Path) -> Result<Rgb8, NoPreview> {
    loop {
        match embedded_preview(path, LONG_SIDE) {
            Err(NoPreview::Busy) => std::thread::sleep(Duration::from_millis(5)),
            preview => return preview,
        }
    }
}

#[test]
fn the_embedded_preview_is_read_and_made_small() {
    let dir = TempDir::new("preview");
    let path = dir.write("scan.dng", &raw_dng(1, Preview::Jpeg));
    let (width, height, rgb) = preview(&path).unwrap();
    assert_eq!((width, height), (PREVIEW_WIDTH / 2, PREVIEW_HEIGHT / 2));
    assert_eq!(corner_colors(width, height, &rgb), "RGBW");
}

#[test]
fn the_preview_is_turned_the_way_the_scan_decodes() {
    let dir = TempDir::new("preview-turned");
    // Held a quarter turn: seen right, the stored picture's left edge is at the top.
    let path = dir.write("scan.dng", &raw_dng(6, Preview::Jpeg));
    let (width, height, rgb) = preview(&path).unwrap();
    assert_eq!((width, height), (PREVIEW_HEIGHT / 2, PREVIEW_WIDTH / 2));
    assert_eq!(corner_colors(width, height, &rgb), "BRWG");
    // The scan itself comes out on its side too, so the two agree.
    let scan = decode(&path).unwrap();
    assert_eq!((scan.width, scan.height), (RAW_HEIGHT, RAW_WIDTH));
}

#[test]
fn a_preview_stored_as_plain_pixels_is_turned_too() {
    let dir = TempDir::new("preview-pixels");
    let path = dir.write("scan.dng", &raw_dng(1, Preview::Pixels));
    let (width, height, rgb) = preview(&path).unwrap();
    assert_eq!((width, height), (PREVIEW_WIDTH / 2, PREVIEW_HEIGHT / 2));
    assert_eq!(corner_colors(width, height, &rgb), "RGBW");
    // Each way a camera says it was held, in EXIF's numbers, and where the corners end up.
    for (orientation, corners) in [(3, "WBGR"), (6, "BRWG"), (8, "GWRB")] {
        let path = dir.write("scan.dng", &raw_dng(orientation, Preview::Pixels));
        let (width, height, rgb) = preview(&path).unwrap();
        let turned = orientation != 3;
        let size = if turned {
            (PREVIEW_HEIGHT / 2, PREVIEW_WIDTH / 2)
        } else {
            (PREVIEW_WIDTH / 2, PREVIEW_HEIGHT / 2)
        };
        assert_eq!((width, height), size, "orientation {orientation}");
        assert_eq!(
            corner_colors(width, height, &rgb),
            corners,
            "orientation {orientation}"
        );
        // The scan itself is turned the same way.
        let scan = decode(&path).unwrap();
        let size = if turned {
            (RAW_HEIGHT, RAW_WIDTH)
        } else {
            (RAW_WIDTH, RAW_HEIGHT)
        };
        assert_eq!((scan.width, scan.height), size, "orientation {orientation}");
    }
}

#[test]
fn a_file_without_a_preview_or_that_isnt_a_raw_has_none() {
    let dir = TempDir::new("preview-missing");
    let bare = dir.write("bare.dng", &raw_dng(1, Preview::None));
    assert!(decode(&bare).is_ok());
    assert_eq!(preview(&bare), Err(NoPreview::Missing));
    let notes = dir.write("notes.NEF", b"not a raw file");
    assert_eq!(preview(&notes), Err(NoPreview::Missing));
    let missing = dir.0.join("missing.NEF");
    assert_eq!(preview(&missing), Err(NoPreview::Missing));
}

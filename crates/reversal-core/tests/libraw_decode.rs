// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0. If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Runs real files through LibRaw, so a change in its behavior or a mistake in our bindings
//! fails here. The raw files are written by the tests: small DNGs with known pixels, from a
//! Bayer sensor and an X-Trans one.
#![cfg(feature = "libraw")]

use std::path::{Path, PathBuf};

use reversal_core::decode::{self, decode, decode_with_capture};
use reversal_core::dng::{self, Compression};
use reversal_core::image::{NRect, Rgb32};
use reversal_core::invert::{self, Adjust, Capture, Hints, Settings, Shot, Taken};
use reversal_core::write_positive;

/// Wider than the positive's 256-pixel tiles, so a flat patch crosses the seam at x = 256.
const WIDTH: usize = 320;
const HEIGHT: usize = 128;
const COLUMNS: usize = 4;
const ROWS: usize = 2;
/// Levels of a 14-bit sensor, written into the file and undone by LibRaw.
const BLACK_LEVEL: u16 = 256;
/// Black on a sensor that keeps it far from 0. Taken for light, it would hide much of the mask.
const HIGH_BLACK_LEVEL: u16 = 4096;
const WHITE_LEVEL: u16 = 16383;
/// Orange film base as linear transmittance. Red stays under the white level but above 75% of
/// it, where LibRaw's default would rescale a frame to its own brightest pixel.
const FILM_BASE: [f32; 3] = [0.85, 0.5, 0.25];
/// Green density above base of each patch, left to right, top row first: a gray scale. All
/// differ, so a flipped or rotated image can't match. The first patch is unexposed film.
const PATCH_DENSITY: [f32; COLUMNS * ROWS] = [0.0, 0.2, 0.4, 0.6, 0.8, 1.0, 1.2, 1.4];
/// Red and blue density of a neutral against green, `bend · g² + slope · g`: the dye layers
/// differ in contrast, as on real film.
/// The curves run under the engine's starting curves, by 0.04 and 0.06 at a green density
/// of 1 and more above it, so the gray scale comes out neutral only if the fit follows the frame.
const NEUTRAL_RED: [f32; 2] = [-0.1, 0.86];
const NEUTRAL_BLUE: [f32; 2] = [0.12, 0.97];
/// Film base without a mask, as light as the orange one's red.
const GRAY_BASE: [f32; 3] = [0.85; 3];
/// Width of the clear film beside the ripples, in pixels.
const CLEAR_STRIP: usize = 48;
/// When the test file says it was taken, as EXIF writes a date and time.
const TAKEN: &str = "2024:03:09 14:30:05";
/// Pixels of each patch edge left out of checks: demosaicing blends across patch borders.
const PATCH_MARGIN: usize = 6;
/// Largest difference from the expected value, on the [0, 1] scale. Well under what any
/// white balance, gamma or rescaling step in decoding would change.
const TOLERANCE: f32 = 0.002;
/// Mean error of AHD on the ripples, and how far a build of LibRaw may differ from it.
const AHD_MEAN_ERROR: f32 = 0.0115;
const AHD_ERROR_TOLERANCE: f32 = 0.0005;
/// Mean error of one pass of the X-Trans method on the ripples, and how far a build of LibRaw
/// may differ from it. Three passes come to 0.0423.
const XTRANS_ONE_PASS_MEAN_ERROR: f32 = 0.0429;
const XTRANS_ERROR_TOLERANCE: f32 = 0.0003;
/// Green samples at white in the bright ripples with clipping, and how far that may differ.
const GREEN_AT_WHITE: i64 = 10602;
const GREEN_AT_WHITE_TOLERANCE: i64 = 100;
/// Largest difference when reading back a positive, which isn't demosaiced: a few 16-bit steps.
const READ_BACK_TOLERANCE: f32 = 4.0 / 65535.0;
/// Largest difference of red or blue from green on a gray patch of the positive, as a share.
const MAX_CAST: f32 = 0.05;

/// Linear transmittance of a patch: T = T_base · 10^-D.
fn patch_rgb(patch: usize) -> [f32; 3] {
    let g = PATCH_DENSITY[patch];
    let density = [
        NEUTRAL_RED[0] * g * g + NEUTRAL_RED[1] * g,
        g,
        NEUTRAL_BLUE[0] * g * g + NEUTRAL_BLUE[1] * g,
    ];
    [0, 1, 2].map(|c| FILM_BASE[c] * 10f32.powf(-density[c]))
}

fn patch_at(x: usize, y: usize) -> usize {
    y * ROWS / HEIGHT * COLUMNS + x * COLUMNS / WIDTH
}

/// Pixel coordinates of a patch without its margin.
fn patch_pixels(patch: usize) -> impl Iterator<Item = (usize, usize)> {
    let (w, h) = (WIDTH / COLUMNS, HEIGHT / ROWS);
    let (left, top) = (patch % COLUMNS * w, patch / COLUMNS * h);
    (top + PATCH_MARGIN..top + h - PATCH_MARGIN)
        .flat_map(move |y| (left + PATCH_MARGIN..left + w - PATCH_MARGIN).map(move |x| (x, y)))
}

fn patch_mean(img: &Rgb32, patch: usize) -> [f32; 3] {
    let mut sum = [0.0; 3];
    let mut count = 0.0;
    for (x, y) in patch_pixels(patch) {
        let px = img.get(x, y);
        (0..3).for_each(|c| sum[c] += px[c]);
        count += 1.0;
    }
    sum.map(|s| s / count)
}

/// The gray scale: linear transmittance at each pixel.
fn gray_scale(x: usize, y: usize) -> [f32; 3] {
    patch_rgb(patch_at(x, y))
}

/// A sensor to write a raw file for. Its mosaic says which channel each pixel records: rows of
/// 0 for red, 1 for green and 2 for blue, repeated across it.
struct Sensor {
    width: usize,
    height: usize,
    mosaic: &'static [&'static [u8]],
    black_level: u16,
    /// Whether the file says that its camera, a Nikon, blended several exposures into it. LibRaw
    /// takes such a file as white balanced already.
    multiple_exposure: bool,
}

const BAYER: Sensor = Sensor {
    width: WIDTH,
    height: HEIGHT,
    mosaic: &[&[0, 1], &[1, 2]], // RGGB
    black_level: BLACK_LEVEL,
    multiple_exposure: false,
};

/// The 6 by 6 X-Trans mosaic, on a sensor of the 512 pixels a side that LibRaw's method for
/// it needs at least.
const XTRANS: Sensor = Sensor {
    width: 576,
    height: 512,
    mosaic: &[
        &[1, 2, 1, 1, 0, 1],
        &[0, 1, 0, 2, 1, 2],
        &[1, 2, 1, 1, 0, 1],
        &[1, 0, 1, 1, 2, 1],
        &[2, 1, 2, 0, 1, 0],
        &[1, 0, 1, 1, 2, 1],
    ],
    ..BAYER
};

/// A scene as a sensor records it, in 16-bit little-endian samples. Scene value 1 is the
/// white level; a sensor can read somewhat above it.
fn mosaic_bytes(sensor: &Sensor, scene: impl Fn(usize, usize) -> [f32; 3]) -> Vec<u8> {
    let range = (WHITE_LEVEL - sensor.black_level) as f32;
    let mut bytes = Vec::with_capacity(sensor.width * sensor.height * 2);
    for y in 0..sensor.height {
        let row = sensor.mosaic[y % sensor.mosaic.len()];
        for x in 0..sensor.width {
            let channel = row[x % row.len()] as usize;
            let level = scene(x, y)[channel] * range + sensor.black_level as f32;
            bytes.extend_from_slice(&(level.round() as u16).to_le_bytes());
        }
    }
    bytes
}

/// One TIFF tag: id, type, count and little-endian value bytes.
fn tag(id: u16, kind: u16, count: u32, value: Vec<u8>) -> (u16, u16, u32, Vec<u8>) {
    (id, kind, count, value)
}

fn shorts(id: u16, values: &[u16]) -> (u16, u16, u32, Vec<u8>) {
    let bytes = values.iter().flat_map(|v| v.to_le_bytes()).collect();
    tag(id, 3, values.len() as u32, bytes)
}

fn long(id: u16, value: u32) -> (u16, u16, u32, Vec<u8>) {
    tag(id, 4, 1, value.to_le_bytes().to_vec())
}

fn ascii(id: u16, text: &str) -> (u16, u16, u32, Vec<u8>) {
    let bytes = [text.as_bytes(), &[0]].concat();
    tag(id, 2, bytes.len() as u32, bytes)
}

/// Numerators over 1000, as RATIONAL (`kind` 5) or SRATIONAL (`kind` 10).
fn thousandths(id: u16, kind: u16, values: &[i32]) -> (u16, u16, u32, Vec<u8>) {
    let bytes = values
        .iter()
        .flat_map(|v| [v.to_le_bytes(), 1000i32.to_le_bytes()].concat())
        .collect();
    tag(id, kind, values.len() as u32, bytes)
}

/// A minimal Bayer DNG. It carries a color matrix and an as-shot white balance like a camera's,
/// so a decode that applied either would come out with different values.
fn raw_dng(scene: impl Fn(usize, usize) -> [f32; 3]) -> Vec<u8> {
    raw_dng_of(&BAYER, scene)
}

/// [`raw_dng`] for any sensor.
fn raw_dng_of(sensor: &Sensor, scene: impl Fn(usize, usize) -> [f32; 3]) -> Vec<u8> {
    const HEADER_LEN: usize = 8;
    let pixels = mosaic_bytes(sensor, scene);
    let pattern = sensor.mosaic.concat();
    let repeat = [sensor.mosaic.len() as u16, sensor.mosaic[0].len() as u16];
    let (width, height, count) = (sensor.width, sensor.height, pattern.len() as u32);
    let (make, as_shot_neutral) = if sensor.multiple_exposure {
        ("NIKON CORPORATION", [500, 800, 700])
    } else {
        ("Reversal", [500, 1000, 700])
    };
    let mut tags = vec![
        long(254, 0), // NewSubfileType: main image
        shorts(256, &[width as u16]),
        shorts(257, &[height as u16]),
        shorts(258, &[16]),    // BitsPerSample
        shorts(259, &[1]),     // Compression: none
        shorts(262, &[32803]), // PhotometricInterpretation: CFA
        ascii(271, make),
        ascii(272, "Test Sensor"),
        long(273, HEADER_LEN as u32), // StripOffsets: pixels follow the header
        shorts(274, &[1]),            // Orientation: as stored
        shorts(277, &[1]),            // SamplesPerPixel
        long(278, height as u32),     // RowsPerStrip
        long(279, pixels.len() as u32),
        shorts(284, &[1]),                    // PlanarConfiguration
        shorts(33421, &repeat),               // CFARepeatPatternDim
        tag(33422, 1, count, pattern),        // CFAPattern
        tag(50706, 1, 4, vec![1, 4, 0, 0]),   // DNGVersion
        tag(50707, 1, 4, vec![1, 1, 0, 0]),   // DNGBackwardVersion
        ascii(50708, "Reversal Test Sensor"), // UniqueCameraModel
        shorts(50714, &[sensor.black_level]), // BlackLevel
        shorts(50717, &[WHITE_LEVEL]),        // WhiteLevel
        thousandths(
            50721, // ColorMatrix1: XYZ to camera
            10,
            &[900, -300, -100, -400, 1200, 200, -100, 200, 600],
        ),
        thousandths(50728, 5, &as_shot_neutral), // AsShotNeutral
        shorts(50778, &[21]),                    // CalibrationIlluminant1: D65
    ];
    // How the camera exposed it, where cameras record it: in an EXIF IFD after the main one.
    let mut exif = vec![
        thousandths(33434, 5, &[250]),   // ExposureTime: 1/4 s
        thousandths(33437, 5, &[8000]),  // FNumber: f/8
        shorts(34855, &[200]),           // ISO
        ascii(36867, TAKEN),             // DateTimeOriginal
        thousandths(37386, 5, &[60000]), // FocalLength: 60 mm
    ];
    if sensor.multiple_exposure {
        let note = nikon_multiple_exposure_note();
        exif.push(tag(37500, 7, note.len() as u32, note)); // MakerNote
    }
    let ifd_offset = HEADER_LEN + pixels.len();
    tags.push(long(34665, 0)); // ExifIFD, placed once the main IFD's size is known
    tags.sort_by_key(|t| t.0);
    let exif_offset = ifd_offset + ifd(&tags, ifd_offset).len();
    for t in tags.iter_mut().filter(|t| t.0 == 34665) {
        t.3 = (exif_offset as u32).to_le_bytes().to_vec();
    }
    let mut file = b"II*\0".to_vec();
    file.extend_from_slice(&(ifd_offset as u32).to_le_bytes());
    file.extend_from_slice(&pixels);
    file.extend_from_slice(&ifd(&tags, ifd_offset));
    file.extend_from_slice(&ifd(&exif, exif_offset));
    file
}

/// A Nikon's MakerNote with one tag, MultiExposure: version, mode 1 for a multiple exposure, number
/// of shots and automatic gain. After its name comes a TIFF file of its own.
fn nikon_multiple_exposure_note() -> Vec<u8> {
    const HEADER_LEN: u32 = 8;
    let mut value = b"0100".to_vec();
    [1u32, 2, 1]
        .iter()
        .for_each(|v| value.extend_from_slice(&v.to_le_bytes()));
    let mut note = b"Nikon\0\x02\x10\0\0II*\0".to_vec();
    note.extend_from_slice(&HEADER_LEN.to_le_bytes());
    note.extend_from_slice(&ifd(&[tag(0xb0, 7, 16, value)], HEADER_LEN as usize));
    note
}

/// One IFD that starts at `offset` in the file, with the values too long to fit in its entries
/// right after it.
fn ifd(tags: &[(u16, u16, u32, Vec<u8>)], offset: usize) -> Vec<u8> {
    let mut values_offset = offset + 2 + 12 * tags.len() + 4;
    let mut out = (tags.len() as u16).to_le_bytes().to_vec();
    let mut values = Vec::new();
    for (id, kind, count, value) in tags {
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
            values_offset += value.len();
            if value.len() % 2 == 1 {
                values.push(0);
                values_offset += 1;
            }
        }
    }
    out.extend_from_slice(&0u32.to_le_bytes()); // no next IFD
    out.extend_from_slice(&values);
    out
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

fn assert_close(actual: [f32; 3], expected: [f32; 3], tolerance: f32, what: &str) {
    for c in 0..3 {
        assert!(
            (actual[c] - expected[c]).abs() <= tolerance,
            "{what}, channel {c}: {actual:?}, expected {expected:?}"
        );
    }
}

fn decode_scene(dir: &TempDir) -> Rgb32 {
    decode(&dir.write("scene.dng", &raw_dng(gray_scale))).unwrap()
}

#[test]
fn decode_returns_linear_camera_rgb_without_white_balance() {
    let dir = TempDir::new("decode-values");
    let scan = decode_scene(&dir);
    assert_eq!((scan.width, scan.height), (WIDTH, HEIGHT));
    assert_eq!(scan.data.len(), WIDTH * HEIGHT * 3);
    for patch in 0..PATCH_DENSITY.len() {
        for (x, y) in patch_pixels(patch) {
            assert_close(
                scan.get(x, y),
                patch_rgb(patch),
                TOLERANCE,
                &format!("patch {patch} at ({x}, {y})"),
            );
        }
    }
}

#[test]
fn the_capture_is_read_with_the_scan() {
    let dir = TempDir::new("decode-capture");
    let path = dir.write("scene.dng", &raw_dng(gray_scale));
    let (scan, capture) = decode_with_capture(&path).unwrap();
    assert_eq!(scan.data, decode(&path).unwrap().data);
    let expected = Capture {
        shutter_s: 0.25,
        iso: 200.0,
        f_number: 8.0,
    };
    assert_eq!(capture, expected);
}

#[test]
fn the_shot_is_read_as_the_file_records_it() {
    let dir = TempDir::new("decode-shot");
    let path = dir.write("scene.dng", &raw_dng(gray_scale));
    let expected = Shot {
        capture: Capture {
            shutter_s: 0.25,
            iso: 200.0,
            f_number: 8.0,
        },
        focal_length_mm: 60.0,
        // The camera's own clock time, whatever this computer's time zone.
        taken: Some(Taken {
            year: 2024,
            month: 3,
            day: 9,
            hour: 14,
            minute: 30,
            second: 5,
        }),
    };
    assert_eq!(decode::shot(&path).unwrap(), expected);
    // The exposure is the one that comes with the scan.
    assert_eq!(decode_with_capture(&path).unwrap().1, expected.capture);
}

#[test]
fn the_shot_of_a_file_that_is_not_a_raw_is_an_error() {
    let dir = TempDir::new("shot-not-raw");
    let path = dir.write("notes.txt", b"not a raw file");
    assert!(decode::shot(&path).is_err());
    assert!(decode::shot(&dir.0.join("missing.NEF")).is_err());
}

#[test]
fn clipped_sensor_values_stop_at_white_and_leave_the_other_channels_alone() {
    let dir = TempDir::new("decode-clipped");
    let clipped: [f32; 3] = [1.3, 0.5, 0.25];
    let path = dir.write("clipped.dng", &raw_dng(|_, _| clipped));
    let scan = decode(&path).unwrap();
    let inner = (PATCH_MARGIN..WIDTH - PATCH_MARGIN).step_by(7);
    for x in inner {
        assert_close(
            scan.get(x, HEIGHT / 2),
            [1.0, 0.5, 0.25],
            TOLERANCE,
            "clipped",
        );
    }
}

/// LibRaw divides the gains of a multiple exposure by the camera's white balance, on top of what it
/// was asked to do. The balance is undone as it was applied, so nothing of either is left.
#[test]
fn a_multiple_exposure_comes_out_as_the_sensor_recorded_it() {
    let dir = TempDir::new("decode-multiple-exposure");
    let camera = Sensor {
        multiple_exposure: true,
        ..BAYER
    };
    let flat: [f32; 3] = [0.8, 0.5, 0.25];
    let path = dir.write("twice.dng", &raw_dng_of(&camera, |_, _| flat));
    let scan = decode(&path).unwrap();
    for x in (PATCH_MARGIN..WIDTH - PATCH_MARGIN).step_by(7) {
        for y in [HEIGHT / 2, HEIGHT / 2 + 1] {
            assert_close(scan.get(x, y), flat, TOLERANCE, &format!("at ({x}, {y})"));
        }
    }
}

/// Fine detail on film: a strip of clear film along the left edge, and beside it concentric ripples
/// from 0.05 to 0.95 of its light, tightening toward the corners.
fn ripples(sensor: &Sensor, x: usize, y: usize) -> f32 {
    if x < CLEAR_STRIP {
        return 1.0;
    }
    let (dx, dy) = (
        x as f32 - sensor.width as f32 / 2.0,
        y as f32 - sensor.height as f32 / 2.0,
    );
    0.5 + 0.45 * ((dx * dx + dy * dy) / 120.0).sin()
}

/// The mean difference of the ripples in a decoded scan from those its sensor recorded, on film
/// that lets `base` through, as a share of that light.
fn ripples_mean_error(dir: &TempDir, sensor: &Sensor, base: [f32; 3]) -> f32 {
    let scene = |x, y| base.map(|light| light * ripples(sensor, x, y));
    let scan = decode(&dir.write("detail.dng", &raw_dng_of(sensor, scene))).unwrap();
    let (mut error, mut samples) = (0.0, 0);
    for y in PATCH_MARGIN..sensor.height - PATCH_MARGIN {
        for x in CLEAR_STRIP + PATCH_MARGIN..sensor.width - PATCH_MARGIN {
            for (value, light) in scan.get(x, y).into_iter().zip(base) {
                error += (value / light - ripples(sensor, x, y)).abs();
                samples += 1;
            }
        }
    }
    error / samples as f32
}

/// Pins the demosaic method by how closely it recovers fine detail. AHD's error is measured;
/// with this tolerance every other method LibRaw offers falls outside it.
#[test]
fn fine_detail_comes_out_as_ahd_demosaics_it() {
    let dir = TempDir::new("decode-detail");
    let mean_error = ripples_mean_error(&dir, &BAYER, GRAY_BASE);
    assert!(
        (mean_error - AHD_MEAN_ERROR).abs() < AHD_ERROR_TOLERANCE,
        "mean error {mean_error}"
    );
}

/// An X-Trans sensor's scan comes back in the same terms: linear, with no white balance.
#[test]
fn an_xtrans_scan_decodes_to_linear_camera_rgb_too() {
    let dir = TempDir::new("decode-xtrans-values");
    let flat: [f32; 3] = [0.7, 0.45, 0.2];
    let path = dir.write("xtrans.dng", &raw_dng_of(&XTRANS, |_, _| flat));
    let scan = decode(&path).unwrap();
    assert_eq!((scan.width, scan.height), (XTRANS.width, XTRANS.height));
    for y in (PATCH_MARGIN..XTRANS.height - PATCH_MARGIN).step_by(5) {
        for x in (PATCH_MARGIN..XTRANS.width - PATCH_MARGIN).step_by(7) {
            assert_close(scan.get(x, y), flat, TOLERANCE, &format!("at ({x}, {y})"));
        }
    }
}

/// Pins the passes of the X-Trans method the way AHD is pinned for Bayer sensors: three
/// passes come closer to the ripples than one, by more than the tolerance.
#[test]
fn fine_detail_from_an_xtrans_sensor_comes_out_as_one_pass_demosaics_it() {
    let dir = TempDir::new("decode-xtrans-detail");
    let mean_error = ripples_mean_error(&dir, &XTRANS, GRAY_BASE);
    assert!(
        (mean_error - XTRANS_ONE_PASS_MEAN_ERROR).abs() < XTRANS_ERROR_TOLERANCE,
        "mean error {mean_error}"
    );
}

/// The orange mask leaves the channels far apart, and a demosaic of them as recorded gets fine
/// detail wrong where it takes one for a guide to another: 4.5 times the error on the Bayer
/// sensor here and 2.5 times on the X-Trans one. Level at the film base, detail comes out as well
/// as from film without a mask, or nearly: X-Trans is 7% off.
#[test]
fn an_orange_mask_costs_no_fine_detail() {
    let dir = TempDir::new("decode-mask");
    let high_black = Sensor {
        black_level: HIGH_BLACK_LEVEL,
        ..BAYER
    };
    for (name, sensor) in [
        ("Bayer", &BAYER),
        ("X-Trans", &XTRANS),
        ("high black", &high_black),
    ] {
        let [gray, orange] =
            [GRAY_BASE, FILM_BASE].map(|base| ripples_mean_error(&dir, sensor, base));
        assert!(
            (orange - gray).abs() < 0.1 * gray,
            "{name}: mean error {orange} with a mask, {gray} without"
        );
    }
}

/// Pins what happens to highlights where it shows. The gains of the balance could push recorded
/// light past white, and more green samples would reach it than the measured count: 13552. Blending
/// clipped channels with the others would leave only 930 there.
#[test]
fn fine_detail_near_white_is_clipped_and_not_rebuilt() {
    let dir = TempDir::new("decode-highlights");
    let scene = |x, y| {
        let level = ripples(&BAYER, x, y) * 1.6;
        [level, level * 0.7, level * 0.4].map(|v| v.min(1.0))
    };
    let scan = decode(&dir.write("highlights.dng", &raw_dng(scene))).unwrap();
    let at_white = scan.pixels().filter(|px| px[1] > 0.9995).count() as i64;
    assert!(
        (at_white - GREEN_AT_WHITE).abs() < GREEN_AT_WHITE_TOLERANCE,
        "{at_white} green samples at white"
    );
}

#[test]
fn decode_is_deterministic() {
    let dir = TempDir::new("decode-repeat");
    assert_eq!(decode_scene(&dir).data, decode_scene(&dir).data);
}

#[test]
fn decoded_negative_converts_to_a_positive_dng_that_reads_back() {
    let dir = TempDir::new("pipeline");
    let scan = decode_scene(&dir);
    let unexposed = NRect {
        x0: 0.0,
        y0: 0.0,
        x1: 0.25,
        y1: 0.5,
    };
    // The gray scale fills the scan, so its densest patches touch the edge and would read as a
    // holder. Drawing the area says where the picture is, as a user would on such a scan.
    let hints = Hints {
        base: Some(unexposed),
        analysis: Some(NRect::centered(invert::DEFAULT_AREA_PERCENT / 100.0)),
        ..Hints::default()
    };
    let estimate = invert::estimate(&scan, &hints);
    assert_close(estimate.base_rgb, FILM_BASE, 0.02, "film base");

    let settings = Settings::new(estimate, Adjust::default());
    let positive = invert::convert(&scan, &settings);
    assert_eq!((positive.width, positive.height), (WIDTH, HEIGHT));

    // Removing the mask and fitting the gray curves keeps the gray scale neutral throughout.
    // The bare film of the first patch lies under the frame's darkest picture, so it rolls off
    // toward black, darker than the next patch but not clipped.
    let film = patch_mean(&positive, 0)[1];
    assert!(0.0 < film && film < patch_mean(&positive, 1)[1], "{film}");
    for patch in 0..PATCH_DENSITY.len() {
        let [r, g, b] = patch_mean(&positive, patch);
        assert!(
            (r - g).abs() < MAX_CAST * g && (b - g).abs() < MAX_CAST * g,
            "patch {patch} isn't neutral: {:?}",
            [r, g, b]
        );
    }
    // More density in the negative means a brighter positive.
    for patch in 1..PATCH_DENSITY.len() {
        let (thin, dense) = (
            patch_mean(&positive, patch - 1),
            patch_mean(&positive, patch),
        );
        for c in 0..3 {
            assert!(
                dense[c] > thin[c],
                "patch {patch}, channel {c}: {dense:?} isn't brighter than {thin:?}"
            );
        }
    }

    // Both ways of storing the positive decode to the same values through LibRaw, pixel for
    // pixel, so damage at a tile seam shows.
    for (name, compression) in [
        ("positive.dng", Compression::None),
        ("positive-ljpeg.dng", Compression::LosslessJpeg),
    ] {
        assert_reads_back(&dir, name, &scan, &settings, compression, &positive);
    }

    // Narrower than a tile, as a small crop can be.
    let mut cropped = settings.clone();
    cropped.adjust.crop = Some(NRect {
        x0: 0.0,
        y0: 0.0,
        x1: 0.6,
        y1: 1.0,
    });
    let narrow = invert::convert(&scan, &cropped);
    assert!(narrow.width < 256);
    assert_reads_back(
        &dir,
        "narrow-ljpeg.dng",
        &scan,
        &cropped,
        Compression::LosslessJpeg,
        &narrow,
    );
}

/// Writes the positive and checks that LibRaw returns its stored values at every pixel, and
/// what the scan's file records about the shot.
fn assert_reads_back(
    dir: &TempDir,
    name: &str,
    scan: &Rgb32,
    settings: &Settings,
    compression: Compression,
    positive: &Rgb32,
) {
    let out = dir.0.join(name);
    let shot = decode::shot(&dir.0.join("scene.dng")).unwrap();
    let source = dng::Source {
        name: "scene.dng",
        shot,
    };
    write_positive(&out, &source, scan.clone(), settings, compression, "test").unwrap();
    // The positive says about the shot what the scan's file says, read the same way.
    assert!(shot.taken.is_some() && shot.focal_length_mm > 0.0);
    assert_eq!(decode::shot(&out).unwrap(), shot, "{name}");
    let back = decode(&out).unwrap();
    assert_eq!(
        (back.width, back.height),
        (positive.width, positive.height),
        "{name}"
    );
    for y in 0..back.height {
        for x in 0..back.width {
            let expected = positive.get(x, y).map(|v| (v / dng::STORED_MAX).min(1.0));
            assert_close(
                back.get(x, y),
                expected,
                READ_BACK_TOLERANCE,
                &format!("{name} at ({x}, {y})"),
            );
        }
    }
}

#[test]
fn a_missing_file_is_an_error() {
    let dir = TempDir::new("decode-missing");
    let err = decode(&dir.0.join("nothing.dng")).unwrap_err();
    assert!(
        err.to_string()
            .starts_with("can't read this raw file (open: "),
        "{err}"
    );
}

#[test]
fn a_file_that_is_not_a_raw_is_an_error() {
    let dir = TempDir::new("decode-garbage");
    let path = dir.write("notes.dng", &[b'x'; 4096]);
    let err = decode(&path).unwrap_err();
    assert!(err.to_string().contains("open"), "{err}");
}

#[test]
fn a_path_with_a_nul_byte_is_an_error() {
    let err = decode(Path::new("bad\0name.dng")).unwrap_err();
    assert!(err.to_string().contains("NUL"), "{err}");
}

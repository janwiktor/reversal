// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0. If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Raw decoding through the system LibRaw (C API).
//!
//! Output is demosaiced, linear, *unbalanced* camera RGB: the negative is measured as
//! transmittance, so no white balance or camera color matrix is applied. The demosaic itself
//! works on channels balanced to the film base, and that balance is undone after it.

use std::ffi::{c_char, c_float, c_int, c_uint, c_ushort, c_void, CStr, CString};
use std::path::Path;
use std::sync::{Mutex, TryLockError};

use crate::embedded::{self, Rgb8};
use crate::image::{for_each_part, Rgb32};
use crate::invert::{self, Capture, Shot, Taken};

/// `LIBRAW_IMAGE_BITMAP`: pixels, not a JPEG thumbnail.
const IMAGE_BITMAP: c_int = 2;
/// `LIBRAW_IMAGE_JPEG`: a JPEG file's bytes.
const IMAGE_JPEG: c_int = 1;

/// `libraw_processed_image_t`.
#[repr(C)]
struct ProcessedImage {
    kind: c_int,
    height: c_ushort,
    width: c_ushort,
    colors: c_ushort,
    bits: c_ushort,
    data_size: c_uint,
    data: [u8; 1],
}

/// The start of `libraw_data_t`, which is what `libraw_init` returns, up to the way the camera
/// was held; nothing after it is read. It has been laid out this way since LibRaw 0.20.
#[repr(C)]
struct DataStart {
    image: *mut c_void,
    /// `libraw_image_sizes_t`: eight sizes and margins, then the row pitch.
    sizes: [c_ushort; 8],
    raw_pitch: c_uint,
    pixel_aspect: f64,
    /// 0 as stored, 3 upside down, 5 a quarter turn counterclockwise, 6 clockwise.
    flip: c_int,
}

/// LibRaw's `flip` in EXIF's numbers for an orientation.
fn exif_orientation_of(flip: c_int) -> u16 {
    match flip {
        3 => 3,
        5 => 8,
        6 => 6,
        _ => 1,
    }
}

/// The start of `libraw_imgother_t`; nothing after these is read.
#[repr(C)]
struct ImgOther {
    iso_speed: c_float,
    shutter: c_float,
    aperture: c_float,
    focal_len: c_float,
    /// A `time_t`, which is this wide wherever [`taken`] reads it.
    timestamp: i64,
}

/// When the scan was taken, from LibRaw's timestamp. LibRaw makes that from a date and time
/// in the file with `mktime`, as if the camera's clock were in this computer's time zone, so
/// `localtime_r` turns it back into what the file says, whatever the zone. The one exception
/// is an hour that a zone's clocks skip when summer time starts: a scan taken in it, by the
/// camera's clock, comes back an hour off on a computer in that zone.
///
/// LibRaw keeps one time for a file. A raw built on TIFF can hold three: when the file was
/// changed, when the picture was taken and when it was digitized. LibRaw keeps the last one it
/// reads, in practice the digitized one. A camera writes all three alike, so this is the time
/// of the scan; a date that was edited afterwards isn't the one that's read.
#[cfg(all(unix, target_pointer_width = "64"))]
fn taken(timestamp: i64) -> Option<Taken> {
    use std::ffi::c_long;

    /// `struct tm`: the fields every Unix has, in the order they all keep, and room for the
    /// ones some add after them.
    #[repr(C)]
    struct Tm {
        sec: c_int,
        min: c_int,
        hour: c_int,
        mday: c_int,
        mon: c_int,
        year: c_int,
        wday: c_int,
        yday: c_int,
        isdst: c_int,
        rest: [u64; 4],
    }

    extern "C" {
        fn localtime_r(time: *const c_long, tm: *mut Tm) -> *mut Tm;
    }

    // No time recorded reads as 0, and no camera scanned film before 1970.
    if timestamp <= 0 {
        return None;
    }
    let mut tm = std::mem::MaybeUninit::<Tm>::zeroed();
    let tm = unsafe {
        if localtime_r(&(timestamp as c_long), tm.as_mut_ptr()).is_null() {
            return None;
        }
        tm.assume_init()
    };
    Some(Taken {
        year: u16::try_from(tm.year + 1900).ok().filter(|y| *y <= 9999)?,
        month: u8::try_from(tm.mon + 1).ok()?,
        day: u8::try_from(tm.mday).ok()?,
        hour: u8::try_from(tm.hour).ok()?,
        minute: u8::try_from(tm.min).ok()?,
        // A leap second has no place in the date and time a file can hold.
        second: u8::try_from(tm.sec.min(59)).ok()?,
    })
}

/// Elsewhere a `time_t` and the way to read it differ, so the positive goes without a time.
#[cfg(not(all(unix, target_pointer_width = "64")))]
fn taken(_timestamp: i64) -> Option<Taken> {
    None
}

/// The start of `libraw_iparams_t`, up to the last field read.
#[repr(C)]
struct IParams {
    guard: [c_char; 4],
    make: [c_char; 64],
    model: [c_char; 64],
    software: [c_char; 64],
    normalized_make: [c_char; 64],
    normalized_model: [c_char; 64],
    maker_index: c_uint,
    raw_count: c_uint,
    dng_version: c_uint,
    is_foveon: c_uint,
    colors: c_int,
    filters: c_uint,
    /// The channel of each pixel in an X-Trans mosaic, by row: 0 red, 1 green, 2 blue.
    xtrans: [[c_char; 6]; 6],
}

/// `LIBRAW_XTRANS`: what `filters` holds for any mosaic of 6 by 6, which is X-Trans in practice.
const FILTERS_XTRANS: c_uint = 9;

/// LibRaw's demosaic setting for a mosaic. Its numbers name methods for Bayer sensors: 3 is
/// AHD. For an X-Trans sensor, 3 and up mean the Markesteijn method in three passes, and 2,
/// only 2, the same method in one pass: 0 and 1 are other, cruder methods for it too. One
/// pass decodes a scan in under half the time, and on film the difference is below the
/// grain, so X-Trans gets 2.
fn demosaic_setting(filters: c_uint) -> c_int {
    if filters == FILTERS_XTRANS {
        2
    } else {
        3
    }
}

/// A square of a sensor's mosaic that holds as many pixels of each channel wherever it starts.
#[derive(Debug, PartialEq)]
struct MosaicBlock {
    side: usize,
    /// Red, green and blue pixels in it.
    counts: [u32; 3],
}

/// The block of a mosaic, from LibRaw's `colors`, `filters` and `xtrans`: about the size of the
/// analysis image's pixels, so that a film base is found in both alike. `None` for a file without
/// a mosaic, whose colors are complete already, and for any mosaic but Bayer and X-Trans.
fn mosaic_block(colors: c_int, filters: c_uint, xtrans: &[[c_char; 6]; 6]) -> Option<MosaicBlock> {
    if colors != 3 {
        return None;
    }
    if filters == FILTERS_XTRANS {
        let counts = [0, 1, 2].map(|c| xtrans.iter().flatten().filter(|&&p| p == c).count() as u32);
        return (counts == [8, 20, 8]).then_some(MosaicBlock { side: 6, counts });
    }
    // Two bits for each pixel of 8 rows by 2: 0 red, 1 or 3 green, 2 blue. A Bayer mosaic
    // repeats every two rows, so its four bytes are alike, and its greens stand corner to corner.
    let square = filters & 0xff;
    let [a, b, c, d] = [0, 2, 4, 6].map(|bit| [0, 1, 2, 1][(square >> bit & 3) as usize]);
    let is_bayer = matches!(
        [a, b, c, d],
        [0, 1, 1, 2] | [2, 1, 1, 0] | [1, 0, 2, 1] | [1, 2, 0, 1]
    );
    (filters == square * 0x0101_0101 && is_bayer).then_some(MosaicBlock {
        side: 4,
        counts: [4, 8, 4],
    })
}

/// The mean of each channel over whole blocks of a mosaic, with `white` at 1: a small picture of
/// the scan that nothing was interpolated for. A pixel of `mosaic` holds its own channel's value
/// and 0 in the others; the second green of a Bayer mosaic can come fourth.
fn block_means(mosaic: &[[u16; 4]], width: usize, white: u16, block: &MosaicBlock) -> Rgb32 {
    let side = block.side;
    let (w, h) = (width / side, mosaic.len() / width.max(1) / side);
    let mut means = Rgb32::new(w, h);
    let to_mean = block.counts.map(|n| 1.0 / (n as f32 * white as f32));
    for_each_part(&mut means.data, 3, |start, part| {
        for (i, mean) in part.as_chunks_mut::<3>().0.iter_mut().enumerate() {
            let at = start / 3 + i;
            let first = at / w * side * width + at % w * side;
            let mut sums = [0u32; 3];
            for row in 0..side {
                for px in &mosaic[first + row * width..][..side] {
                    let [r, g, b, g2] = px.map(|v| u32::from(v.min(white)));
                    sums[0] += r;
                    sums[1] += g + g2;
                    sums[2] += b;
                }
            }
            *mean = [0, 1, 2].map(|c| sums[c] as f32 * to_mean[c]);
        }
    });
    means
}

/// Gains for the channels of the mosaic in an unpacked file, under which its film base is gray.
/// `None` where there is no mosaic to balance.
///
/// # Safety
/// `lr` is a LibRaw handle with a file unpacked.
unsafe fn film_base_gains(lr: *mut c_void) -> Result<Option<[f32; 3]>, DecodeError> {
    let block = libraw_get_iparams(lr)
        .as_ref()
        .and_then(|p| mosaic_block(p.colors, p.filters, &p.xtrans));
    let Some(block) = block else {
        return Ok(None);
    };
    // Processing starts over from the unpacked file, so this copy changes nothing in it, and it
    // takes the memory that processing uses for its own.
    check(libraw_raw2image(lr), "mosaic")?;
    libraw_subtract_black(lr);
    let image = (*lr.cast::<DataStart>()).image.cast::<[u16; 4]>();
    let size = |v: c_int| usize::try_from(v).unwrap_or(0);
    let (w, h) = (size(libraw_get_iwidth(lr)), size(libraw_get_iheight(lr)));
    let white = u16::try_from(libraw_get_color_maximum(lr)).unwrap_or(0);
    if image.is_null() || white == 0 || w < block.side || h < block.side {
        return Ok(None);
    }
    let mosaic = std::slice::from_raw_parts(image, w * h);
    let means = block_means(mosaic, w, white, &block);
    Ok(Some(invert::demosaic_gains(&means)))
}

#[link(name = "raw")]
extern "C" {
    fn libraw_init(flags: c_uint) -> *mut c_void;
    fn libraw_open_file(lr: *mut c_void, path: *const c_char) -> c_int;
    fn libraw_unpack(lr: *mut c_void) -> c_int;
    fn libraw_unpack_thumb(lr: *mut c_void) -> c_int;
    fn libraw_dcraw_make_mem_thumb(lr: *mut c_void, errc: *mut c_int) -> *mut ProcessedImage;
    fn libraw_raw2image(lr: *mut c_void) -> c_int;
    fn libraw_subtract_black(lr: *mut c_void);
    fn libraw_dcraw_process(lr: *mut c_void) -> c_int;
    fn libraw_dcraw_make_mem_image(lr: *mut c_void, errc: *mut c_int) -> *mut ProcessedImage;
    fn libraw_dcraw_clear_mem(img: *mut ProcessedImage);
    fn libraw_close(lr: *mut c_void);
    fn libraw_strerror(code: c_int) -> *const c_char;
    fn libraw_set_output_color(lr: *mut c_void, value: c_int);
    fn libraw_set_output_bps(lr: *mut c_void, value: c_int);
    fn libraw_set_gamma(lr: *mut c_void, index: c_int, value: c_float);
    fn libraw_set_no_auto_bright(lr: *mut c_void, value: c_int);
    fn libraw_set_user_mul(lr: *mut c_void, index: c_int, value: c_float);
    fn libraw_set_highlight(lr: *mut c_void, value: c_int);
    fn libraw_set_demosaic(lr: *mut c_void, value: c_int);
    fn libraw_set_adjust_maximum_thr(lr: *mut c_void, value: c_float);
    fn libraw_get_imgother(lr: *mut c_void) -> *const ImgOther;
    fn libraw_get_iparams(lr: *mut c_void) -> *const IParams;
    fn libraw_get_iheight(lr: *mut c_void) -> c_int;
    fn libraw_get_iwidth(lr: *mut c_void) -> c_int;
    fn libraw_get_color_maximum(lr: *mut c_void) -> c_int;
    fn libraw_get_pre_mul(lr: *mut c_void, index: c_int) -> c_float;
}

#[derive(Debug)]
pub struct DecodeError(pub String);

impl std::fmt::Display for DecodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "can't read this raw file ({})", self.0)
    }
}

impl std::error::Error for DecodeError {}

struct Handle(*mut c_void);

impl Drop for Handle {
    fn drop(&mut self) {
        unsafe { libraw_close(self.0) }
    }
}

fn check(code: c_int, step: &str) -> Result<(), DecodeError> {
    if code == 0 {
        return Ok(());
    }
    let msg = unsafe { CStr::from_ptr(libraw_strerror(code)) }.to_string_lossy();
    Err(DecodeError(format!("{step}: {msg}")))
}

#[cfg(unix)]
fn path_bytes(path: &Path) -> Vec<u8> {
    use std::os::unix::ffi::OsStrExt;
    path.as_os_str().as_bytes().to_vec()
}

#[cfg(not(unix))]
fn path_bytes(path: &Path) -> Vec<u8> {
    path.to_string_lossy().into_owned().into_bytes()
}

/// One decode at a time. We link plain `libraw`, not its thread-safe `libraw_r`, and a build
/// with OpenMP slows to a crawl when several decodes each start a thread for every core.
static DECODING: Mutex<()> = Mutex::new(());

/// Why a raw file gave no preview.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoPreview {
    /// A scan is being decoded, and LibRaw does one thing at a time. Worth asking again.
    Busy,
    /// The file embeds none, or none that can be shown.
    Missing,
}

/// The preview a camera embedded in a raw file, with its long side at most `long_side`
/// pixels: the scan as the camera rendered it, so a negative. It never waits for a decode to
/// end, which can take seconds: it says it's busy.
pub fn embedded_preview(path: &Path, long_side: usize) -> Result<Rgb8, NoPreview> {
    let _one_at_a_time = match DECODING.try_lock() {
        Ok(guard) => guard,
        Err(TryLockError::Poisoned(e)) => e.into_inner(),
        Err(TryLockError::WouldBlock) => return Err(NoPreview::Busy),
    };
    let c_path = CString::new(path_bytes(path)).map_err(|_| NoPreview::Missing)?;
    unsafe {
        let lr = libraw_init(0);
        if lr.is_null() {
            return Err(NoPreview::Missing);
        }
        let _handle = Handle(lr);
        if libraw_open_file(lr, c_path.as_ptr()) != 0 || libraw_unpack_thumb(lr) != 0 {
            return Err(NoPreview::Missing);
        }
        let mut err = 0;
        let img = libraw_dcraw_make_mem_thumb(lr, &mut err);
        if img.is_null() {
            return Err(NoPreview::Missing);
        }
        let (width, height) = ((*img).width as usize, (*img).height as usize);
        let (kind, colors, bits) = ((*img).kind, (*img).colors, (*img).bits);
        let data = std::slice::from_raw_parts((*img).data.as_ptr(), (*img).data_size as usize);
        let preview = match kind {
            IMAGE_JPEG => embedded::from_jpeg(data, long_side),
            // A few cameras embed plain pixels. Their size is checked where they're read.
            // LibRaw hands a JPEG on with the way the camera was held in its EXIF, and
            // plain pixels as stored, so those are turned here, as the scan will be.
            IMAGE_BITMAP if colors == 3 && bits == 8 => {
                let held = exif_orientation_of((*lr.cast::<DataStart>()).flip);
                embedded::from_rgb8(width, height, data, long_side, held)
            }
            _ => None,
        };
        libraw_dcraw_clear_mem(img);
        preview.ok_or(NoPreview::Missing)
    }
}

/// Decode a camera raw or DNG to linear camera RGB in [0, 1].
pub fn decode(path: &Path) -> Result<Rgb32, DecodeError> {
    decode_with_capture(path).map(|(scan, _)| scan)
}

/// What an open file records about the shot.
fn shot_of(other: Option<&ImgOther>) -> Shot {
    // Unrecorded, or nonsense, reads as 0: unknown.
    let known = |v: c_float| if v.is_finite() && v > 0.0 { v } else { 0.0 };
    match other {
        Some(o) => Shot {
            capture: Capture {
                shutter_s: known(o.shutter),
                iso: known(o.iso_speed),
                f_number: known(o.aperture),
            },
            focal_length_mm: known(o.focal_len),
            taken: taken(o.timestamp),
        },
        None => Shot::default(),
    }
}

/// Whether a file starts as a Canon CRW does: its byte order, the length of its header, then
/// these eight letters. LibRaw reads the time in one as seconds, not as a date and time, so
/// [`taken`] would turn it into a time that's off by this computer's distance from UTC, and
/// differs from one computer to the next.
fn starts_as_crw(start: &[u8]) -> bool {
    start.get(6..14) == Some(b"HEAPCCDR")
}

fn is_crw(path: &Path) -> bool {
    use std::io::Read;
    let mut start = [0; 14];
    std::fs::File::open(path)
        .and_then(|mut file| file.read_exact(&mut start))
        .is_ok_and(|()| starts_as_crw(&start))
}

/// What the file LibRaw has open as `lr`, read from `path`, records about the shot. A Canon CRW
/// goes without its time: see [`starts_as_crw`].
///
/// # Safety
/// `lr` is a LibRaw handle with a file open.
unsafe fn open_file_shot(lr: *mut c_void, path: &Path) -> Shot {
    let mut shot = shot_of(libraw_get_imgother(lr).as_ref());
    if is_crw(path) {
        shot.taken = None;
    }
    shot
}

/// What a raw file records about the shot, read without decoding its pixels. A Canon CRW goes
/// without its time: see [`starts_as_crw`].
pub fn shot(path: &Path) -> Result<Shot, DecodeError> {
    let _one_at_a_time = DECODING.lock().unwrap_or_else(|e| e.into_inner());
    let c_path = CString::new(path_bytes(path))
        .map_err(|_| DecodeError("path contains a NUL byte".into()))?;
    unsafe {
        let lr = libraw_init(0);
        if lr.is_null() {
            return Err(DecodeError("libraw_init failed".into()));
        }
        let _handle = Handle(lr);
        check(libraw_open_file(lr, c_path.as_ptr()), "open")?;
        Ok(open_file_shot(lr, path))
    }
}

/// [`decode`], and how the camera exposed the scan, as the file records it.
pub fn decode_with_capture(path: &Path) -> Result<(Rgb32, Capture), DecodeError> {
    decode_with_shot(path).map(|(scan, shot)| (scan, shot.capture))
}

/// [`decode`], and what the file records about the shot, as [`shot`] reads it: both from
/// opening the file once.
pub fn decode_with_shot(path: &Path) -> Result<(Rgb32, Shot), DecodeError> {
    let _one_at_a_time = DECODING.lock().unwrap_or_else(|e| e.into_inner());
    let c_path = CString::new(path_bytes(path))
        .map_err(|_| DecodeError("path contains a NUL byte".into()))?;
    unsafe {
        let lr = libraw_init(0);
        if lr.is_null() {
            return Err(DecodeError("libraw_init failed".into()));
        }
        let handle = Handle(lr);
        libraw_set_output_color(lr, 0); // raw camera space
        libraw_set_output_bps(lr, 16);
        libraw_set_gamma(lr, 0, 1.0);
        libraw_set_gamma(lr, 1, 1.0);
        libraw_set_no_auto_bright(lr, 1);
        libraw_set_highlight(lr, 0); // clip
        libraw_set_adjust_maximum_thr(lr, 0.0); // same scale for every frame of a roll
        check(libraw_open_file(lr, c_path.as_ptr()), "open")?;
        // The mosaic is known once the file is open, and the method is read when processing.
        let filters = libraw_get_iparams(lr).as_ref().map_or(0, |p| p.filters);
        libraw_set_demosaic(lr, demosaic_setting(filters));
        let shot = open_file_shot(lr, path);
        check(libraw_unpack(lr), "unpack")?;
        // A demosaic takes detail in one channel as a guide to the others, and the orange mask
        // leaves them far apart, so it works on channels that are level at the film base.
        let gains = film_base_gains(lr)?;
        // The fourth is a Bayer mosaic's second green: at 0 it follows the first.
        let [r, g, b] = gains.unwrap_or([1.0; 3]);
        let second_green = if gains.is_some() { 0.0 } else { 1.0 };
        for (i, gain) in (0..).zip([r, g, b, second_green]) {
            libraw_set_user_mul(lr, i, gain);
        }
        if gains.is_some() {
            // Still no rebuilding: this scales the gains so that the largest is 1, and nothing
            // clips that the sensor recorded. A sensor can read a little above its white, by up to
            // 3.4% on the scans tested. Such a sample clips before the demosaic in the channel
            // with the largest gain, and after it in the others.
            libraw_set_highlight(lr, 1);
        }
        check(libraw_dcraw_process(lr), "process")?;
        // What to undo is what LibRaw applied: for a multiple exposure of some cameras it also
        // divides by the camera's own white balance.
        let undo = match gains {
            Some(_) => [0, 1, 2].map(|c| 1.0 / libraw_get_pre_mul(lr, c)),
            None => [1.0; 3],
        };
        let mut err = 0;
        let img = libraw_dcraw_make_mem_image(lr, &mut err);
        // The image is a copy of its own, so LibRaw's buffers can go before ours is made. Kept
        // until the end, they'd make this the most memory a conversion ever holds.
        drop(handle);
        if img.is_null() {
            check(err, "output")?;
            return Err(DecodeError("no image returned".into()));
        }
        let (w, h) = ((*img).width as usize, (*img).height as usize);
        let (kind, colors, bits) = ((*img).kind, (*img).colors as usize, (*img).bits);
        let data_size = (*img).data_size as usize;
        // Trust nothing about the buffer before reading it: its size has to be what the header
        // says, and this library build may have been compiled with other options.
        let result = if kind != IMAGE_BITMAP || colors != 3 || bits != 16 {
            Err(DecodeError(format!(
                "unsupported output: kind {kind}, {colors} colors, {bits} bits"
            )))
        } else if w == 0 || h == 0 || data_size != w * h * 3 * 2 {
            Err(DecodeError(format!(
                "image data is {data_size} bytes for {w}x{h} pixels"
            )))
        } else {
            let samples = std::slice::from_raw_parts((*img).data.as_ptr() as *const u16, w * h * 3);
            // A channel that was scaled down can pass white, where the sensor or the demosaic did.
            let mut data = vec![0.0; samples.len()];
            for_each_part(&mut data, 3, |start, part| {
                let from = samples[start..].as_chunks::<3>().0;
                for (px, stored) in part.as_chunks_mut::<3>().0.iter_mut().zip(from) {
                    *px = [0, 1, 2].map(|c| (stored[c] as f32 / 65535.0 * undo[c]).min(1.0));
                }
            });
            Ok((
                Rgb32 {
                    width: w,
                    height: h,
                    data,
                },
                shot,
            ))
        };
        libraw_dcraw_clear_mem(img);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_time_recorded_is_no_time() {
        assert_eq!(taken(0), None);
        assert_eq!(taken(-86_400), None);
    }

    #[cfg(all(unix, target_pointer_width = "64"))]
    #[test]
    fn a_time_is_read_back_as_a_date() {
        // Noon on the second day of 2001 somewhere, so the same year and month everywhere.
        let read = taken(978_436_800).unwrap();
        assert_eq!((read.year, read.month), (2001, 1));
        assert!((1..=3).contains(&read.day));
    }

    #[test]
    fn a_canon_crw_is_known_by_how_it_starts() {
        assert!(starts_as_crw(b"II\x1a\0\0\0HEAPCCDR\x02\0"));
        assert!(!starts_as_crw(b"II*\0\x08\0\0\0\x1c\0\xfe\0\x04\0"));
        assert!(!starts_as_crw(b"II\x1a\0"));
    }

    /// What LibRaw leaves in `xtrans` for a sensor that isn't X-Trans.
    const NO_MAP: [[c_char; 6]; 6] = [[0; 6]; 6];

    #[test]
    fn only_a_bayer_or_xtrans_mosaic_is_balanced() {
        // The four ways a Bayer mosaic can start, with the second green as 1 or as 3.
        for filters in [
            0x9494_9494,
            0x1616_1616,
            0x6161_6161,
            0x4949_4949,
            0xb4b4_b4b4,
            0x1e1e_1e1e,
            0xe1e1_e1e1,
            0x4b4b_4b4b,
        ] {
            let bayer = MosaicBlock {
                side: 4,
                counts: [4, 8, 4],
            };
            assert_eq!(
                mosaic_block(3, filters, &NO_MAP),
                Some(bayer),
                "{filters:x}"
            );
        }
        let mut xtrans = [
            [1, 2, 1, 1, 0, 1],
            [0, 1, 0, 2, 1, 2],
            [1, 2, 1, 1, 0, 1],
            [1, 0, 1, 1, 2, 1],
            [2, 1, 2, 0, 1, 0],
            [1, 0, 1, 1, 2, 1],
        ];
        let block = mosaic_block(3, FILTERS_XTRANS, &xtrans).unwrap();
        assert_eq!((block.side, block.counts), (6, [8, 20, 8]));
        // LibRaw calls any mosaic of 6 by 6 X-Trans, such as this one with a red pixel for a blue.
        xtrans[0][1] = 0;
        assert_eq!(mosaic_block(3, FILTERS_XTRANS, &xtrans), None);
        // No mosaic, as in a linear DNG, a mosaic of 16 by 16, one with rows of its own, one with
        // too much red, two with greens side by side and above each other, and four colors.
        for (colors, filters) in [
            (3, 0),
            (3, 1),
            (3, 0x9494_9461),
            (3, 0x8484_8484),
            (3, 0x5858_5858),
            (3, 0x6464_6464),
            (4, 0xb4b4_b4b4),
            (1, 0),
        ] {
            let block = mosaic_block(colors, filters, &NO_MAP);
            assert_eq!(block, None, "{colors} {filters:x}");
        }
    }

    #[test]
    fn a_block_of_a_mosaic_gives_each_channels_mean() {
        // Two blocks by two and an odd row and column over. RGGB, with the second green fourth.
        let (width, height) = (9, 9);
        let level = |x: usize, y: usize| 100 * (x / 4 + 2 * (y / 4) + 1) as u16;
        let mosaic: Vec<[u16; 4]> = (0..width * height)
            .map(|i| {
                let (x, y) = (i % width, i / width);
                let mut px = [0; 4];
                let (channel, times) = [[(0, 3), (1, 2)], [(3, 2), (2, 1)]][y % 2][x % 2];
                px[channel] = level(x, y) * times;
                px
            })
            .collect();
        let block = mosaic_block(3, 0xb4b4_b4b4, &NO_MAP).unwrap();
        let means = block_means(&mosaic, width, 1000, &block);
        assert_eq!((means.width, means.height), (2, 2));
        for (i, px) in means.pixels().enumerate() {
            let level = 0.1 * (i + 1) as f32;
            // The last block's red is over white, where the sensor's range ends.
            for (got, want) in px.iter().zip([3.0, 2.0, 1.0]) {
                assert!(
                    (got - (level * want).min(1.0)).abs() < 1e-6,
                    "{px:?} at {i}"
                );
            }
        }
    }

    #[test]
    fn a_preview_says_its_busy_while_a_scan_decodes() {
        // What a decode holds from start to end.
        let _decoding = DECODING.lock().unwrap_or_else(|e| e.into_inner());
        let preview = embedded_preview(Path::new("scan.NEF"), 256);
        assert_eq!(preview, Err(NoPreview::Busy));
    }
}

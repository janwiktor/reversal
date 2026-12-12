// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0. If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Raw decoding through the system LibRaw (C API).
//!
//! Output is demosaiced, linear, *unbalanced* camera RGB: the negative is measured as
//! transmittance, so no white balance or camera color matrix is applied.

use std::ffi::{c_char, c_float, c_int, c_uint, c_ushort, c_void, CStr, CString};
use std::path::Path;
use std::sync::{Mutex, TryLockError};

use crate::embedded::{self, Rgb8};
use crate::image::Rgb32;
use crate::invert::Capture;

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
}

#[link(name = "raw")]
extern "C" {
    fn libraw_init(flags: c_uint) -> *mut c_void;
    fn libraw_open_file(lr: *mut c_void, path: *const c_char) -> c_int;
    fn libraw_unpack(lr: *mut c_void) -> c_int;
    fn libraw_unpack_thumb(lr: *mut c_void) -> c_int;
    fn libraw_dcraw_make_mem_thumb(lr: *mut c_void, errc: *mut c_int) -> *mut ProcessedImage;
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

/// [`decode`], and how the camera exposed the scan, as the file records it.
pub fn decode_with_capture(path: &Path) -> Result<(Rgb32, Capture), DecodeError> {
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
        libraw_set_demosaic(lr, 3); // AHD
        libraw_set_adjust_maximum_thr(lr, 0.0); // same scale for every frame of a roll
        for i in 0..4 {
            libraw_set_user_mul(lr, i, 1.0);
        }
        check(libraw_open_file(lr, c_path.as_ptr()), "open")?;
        let other = libraw_get_imgother(lr);
        // Unrecorded, or nonsense, reads as 0: unknown.
        let known = |v: c_float| if v.is_finite() && v > 0.0 { v } else { 0.0 };
        let capture = match other.as_ref() {
            Some(o) => Capture {
                shutter_s: known(o.shutter),
                iso: known(o.iso_speed),
                f_number: known(o.aperture),
            },
            None => Capture::default(),
        };
        check(libraw_unpack(lr), "unpack")?;
        check(libraw_dcraw_process(lr), "process")?;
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
            let data = samples.iter().map(|&v| v as f32 / 65535.0).collect();
            Ok((
                Rgb32 {
                    width: w,
                    height: h,
                    data,
                },
                capture,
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
    fn a_preview_says_its_busy_while_a_scan_decodes() {
        // What a decode holds from start to end.
        let _decoding = DECODING.lock().unwrap_or_else(|e| e.into_inner());
        let preview = embedded_preview(Path::new("scan.NEF"), 256);
        assert_eq!(preview, Err(NoPreview::Busy));
    }
}

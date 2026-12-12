// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0. If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Interleaved floating-point RGB image buffer.

use crate::priority::Priority;

/// Linear RGB image, interleaved, row-major. Values are relative to sensor white (1.0).
#[derive(Clone, Debug)]
pub struct Rgb32 {
    pub width: usize,
    pub height: usize,
    pub data: Vec<f32>,
}

/// Pixel rectangle: rows `top..bottom`, columns `left..right`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Rect {
    pub top: usize,
    pub bottom: usize,
    pub left: usize,
    pub right: usize,
}

impl Rect {
    pub fn clamp(self, width: usize, height: usize) -> Rect {
        Rect {
            top: self.top.min(height),
            bottom: self.bottom.min(height).max(self.top.min(height)),
            left: self.left.min(width),
            right: self.right.min(width).max(self.left.min(width)),
        }
    }
}

/// Rectangle in normalized image coordinates (0..1, origin top-left), so the same
/// region applies to the full scan and to any downsampled copy of it.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct NRect {
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
}

impl NRect {
    pub const FULL: NRect = NRect {
        x0: 0.0,
        y0: 0.0,
        x1: 1.0,
        y1: 1.0,
    };

    /// Centered rectangle covering `share` (0.1…1) of each side.
    pub fn centered(share: f32) -> NRect {
        let margin = (1.0 - share.clamp(0.1, 1.0)) / 2.0;
        NRect {
            x0: margin,
            y0: margin,
            x1: 1.0 - margin,
            y1: 1.0 - margin,
        }
    }

    /// Pixel rectangle in an image of the given size (at least 1×1).
    pub fn to_pixels(self, width: usize, height: usize) -> Rect {
        let (w, h) = (width as f32, height as f32);
        let x0 = self.x0.min(self.x1).clamp(0.0, 1.0);
        let x1 = self.x0.max(self.x1).clamp(0.0, 1.0);
        let y0 = self.y0.min(self.y1).clamp(0.0, 1.0);
        let y1 = self.y0.max(self.y1).clamp(0.0, 1.0);
        let left = ((x0 * w).round() as usize).min(width.saturating_sub(1));
        let top = ((y0 * h).round() as usize).min(height.saturating_sub(1));
        Rect {
            top,
            bottom: ((y1 * h).round() as usize).clamp(top + 1, height.max(top + 1)),
            left,
            right: ((x1 * w).round() as usize).clamp(left + 1, width.max(left + 1)),
        }
    }

    pub fn from_pixels(r: Rect, width: usize, height: usize) -> NRect {
        let (w, h) = (width as f32, height as f32);
        NRect {
            x0: r.left as f32 / w,
            y0: r.top as f32 / h,
            x1: r.right as f32 / w,
            y1: r.bottom as f32 / h,
        }
    }
}

impl Rgb32 {
    /// Rotate by `degrees` (clockwise positive) about the center, same canvas size, sampled
    /// as [`turned_pixel`] says; corners outside the source are filled from the nearest edge.
    pub fn straighten(&self, degrees: f32) -> Rgb32 {
        if degrees.abs() < 1e-3 {
            return self.clone();
        }
        let w = self.width;
        let turn = degrees.to_radians().sin_cos();
        let mut out = Rgb32::new(w, self.height);
        // Each pixel reads only the scan, so the parts don't depend on each other.
        for_each_part(&mut out.data, 3, |start, part| {
            for (i, px) in part.as_chunks_mut::<3>().0.iter_mut().enumerate() {
                let at = start / 3 + i;
                *px = self.turned(at % w, at / w, turn);
            }
        });
        out
    }

    /// One pixel of this image turned about its center, for the sine and cosine of the angle.
    fn turned(&self, x: usize, y: usize, turn: (f32, f32)) -> [f32; 3] {
        turned_pixel(self.width, self.height, |x, y| self.get(x, y), x, y, turn)
    }
}

/// Weights of the four samples around a point `t` of the way from the second to the third,
/// for the Catmull-Rom cubic: the curve passes through every sample, so a point on a sample
/// keeps its value, and between samples it follows their slope where a straight line would
/// flatten it.
fn catmull_rom(t: f32) -> [f32; 4] {
    let (t2, t3) = (t * t, t * t * t);
    [
        -0.5 * t3 + t2 - 0.5 * t,
        1.5 * t3 - 2.5 * t2 + 1.0,
        -1.5 * t3 + 2.0 * t2 + 0.5 * t,
        0.5 * t3 - 0.5 * t2,
    ]
}

/// One pixel of a `w` by `h` image turned about its center, for the sine and cosine of the
/// angle; `get` reads a pixel of the image.
///
/// The point it comes from lies between pixels, so it's read from the 4 by 4 around it with a
/// Catmull-Rom cubic. A blend of the nearest 2 by 2 would soften fine detail, and by an amount
/// that changes across the image with how far the point is from a pixel. A cubic overshoots at
/// a hard edge, so the result is held within the nearest 2 by 2: no value appears that the
/// scan doesn't have there, below zero or above white.
#[inline]
fn turned_pixel(
    w: usize,
    h: usize,
    get: impl Fn(usize, usize) -> [f32; 3],
    x: usize,
    y: usize,
    (s, c): (f32, f32),
) -> [f32; 3] {
    let (cx, cy) = ((w as f32 - 1.0) / 2.0, (h as f32 - 1.0) / 2.0);
    // Inverse rotation: where does this output pixel come from?
    let (dx, dy) = (x as f32 - cx, y as f32 - cy);
    let sx = (c * dx + s * dy + cx).clamp(0.0, (w - 1) as f32);
    let sy = (-s * dx + c * dy + cy).clamp(0.0, (h - 1) as f32);
    let (x1, y1) = (sx.floor() as usize, sy.floor() as usize);
    let (weights_x, weights_y) = (catmull_rom(sx - x1 as f32), catmull_rom(sy - y1 as f32));
    // The four columns and rows around the point. Past an edge, the edge pixel again.
    let columns = [
        x1.saturating_sub(1),
        x1,
        (x1 + 1).min(w - 1),
        (x1 + 2).min(w - 1),
    ];
    let rows = [
        y1.saturating_sub(1),
        y1,
        (y1 + 1).min(h - 1),
        (y1 + 2).min(h - 1),
    ];
    let mut sum = [0.0f32; 3];
    let (mut low, mut high) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
    for (j, &row) in rows.iter().enumerate() {
        let mut along = [0.0f32; 3];
        for (i, &column) in columns.iter().enumerate() {
            let px = get(column, row);
            let nearest = (1..=2).contains(&i) && (1..=2).contains(&j);
            for k in 0..3 {
                along[k] += px[k] * weights_x[i];
                if nearest {
                    low[k] = low[k].min(px[k]);
                    high[k] = high[k].max(px[k]);
                }
            }
        }
        for k in 0..3 {
            sum[k] += along[k] * weights_y[j];
        }
    }
    [0, 1, 2].map(|k| sum[k].max(low[k]).min(high[k]))
}

/// A full scan kept for looking at closely: 16 bits a channel, which holds what a sensor
/// records in half the memory of an [`Rgb32`]. Only parts of it are ever turned back.
#[derive(Clone, Debug)]
pub struct Scan16 {
    pub width: usize,
    pub height: usize,
    data: Vec<u16>,
}

impl Scan16 {
    const WHITE: f32 = u16::MAX as f32;

    pub fn new(scan: &Rgb32) -> Scan16 {
        let mut data = vec![0u16; scan.data.len()];
        for_each_part(&mut data, 3, |start, part| {
            for (out, &v) in part.iter_mut().zip(&scan.data[start..]) {
                *out = (v.clamp(0.0, 1.0) * Self::WHITE + 0.5) as u16;
            }
        });
        Scan16 {
            width: scan.width,
            height: scan.height,
            data,
        }
    }

    pub fn bytes(&self) -> usize {
        std::mem::size_of_val(self.data.as_slice())
    }

    fn get(&self, x: usize, y: usize) -> [f32; 3] {
        let i = (y * self.width + x) * 3;
        [0, 1, 2].map(|c| f32::from(self.data[i + c]) / Self::WHITE)
    }

    /// The pixels of `r` on this scan turned by `degrees`, as [`Rgb32::straighten`] and then
    /// [`Rgb32::crop`] would give them, each `factor` pixels a side averaged into one, as
    /// [`Rgb32::downsample`] would. Only the result is held: the rest is never turned, and the
    /// part is never held at the scan's own size.
    pub fn straightened_part(&self, degrees: f32, r: Rect, factor: usize) -> Rgb32 {
        let r = r.clamp(self.width, self.height);
        let (w, h) = (self.width, self.height);
        let (part_w, part_h) = (r.right - r.left, r.bottom - r.top);
        if part_w == 0 || part_h == 0 {
            return Rgb32::new(0, 0);
        }
        let factor = factor.max(1);
        let (out_w, out_h) = ((part_w / factor).max(1), (part_h / factor).max(1));
        let mut out = Rgb32::new(out_w, out_h);
        let turned = degrees.abs() >= 1e-3;
        let turn = degrees.to_radians().sin_cos();
        // One pixel of the straightened scan.
        let straight = |x: usize, y: usize| {
            if !turned {
                return self.get(x, y);
            }
            // Sampled as `Rgb32::straighten` samples it.
            turned_pixel(w, h, |x, y| self.get(x, y), x, y, turn)
        };
        let norm = 1.0 / (factor * factor) as f32;
        for_each_part(&mut out.data, 3, |start, part| {
            for (i, px) in part.as_chunks_mut::<3>().0.iter_mut().enumerate() {
                let at = start / 3 + i;
                let (left, top) = (r.left + at % out_w * factor, r.top + at / out_w * factor);
                let mut sum = [0.0f32; 3];
                for dy in 0..factor {
                    for dx in 0..factor {
                        // Past the part's edge, its last pixel again, as `downsample` does.
                        let p =
                            straight((left + dx).min(r.right - 1), (top + dy).min(r.bottom - 1));
                        for k in 0..3 {
                            sum[k] += p[k];
                        }
                    }
                }
                *px = sum.map(|v| v * norm);
            }
        });
        out
    }
}

impl Rgb32 {
    pub fn new(width: usize, height: usize) -> Self {
        Rgb32 {
            width,
            height,
            data: vec![0.0; width * height * 3],
        }
    }

    pub fn pixels(&self) -> impl Iterator<Item = [f32; 3]> + '_ {
        self.data.as_chunks::<3>().0.iter().copied()
    }

    #[inline]
    pub fn get(&self, x: usize, y: usize) -> [f32; 3] {
        let i = (y * self.width + x) * 3;
        [self.data[i], self.data[i + 1], self.data[i + 2]]
    }

    /// Box-filter downsample by an integer factor (drops partial edge blocks).
    /// Each side keeps at least one pixel, so very thin images stay valid.
    pub fn downsample(&self, factor: usize) -> Rgb32 {
        if factor <= 1 || self.data.is_empty() {
            return self.clone();
        }
        let (w, h) = ((self.width / factor).max(1), (self.height / factor).max(1));
        let mut out = Rgb32::new(w, h);
        let norm = 1.0 / (factor * factor) as f32;
        for y in 0..h {
            for x in 0..w {
                let mut acc = [0.0f32; 3];
                for dy in 0..factor {
                    let row = (y * factor + dy).min(self.height - 1) * self.width;
                    for dx in 0..factor {
                        let i = (row + (x * factor + dx).min(self.width - 1)) * 3;
                        acc[0] += self.data[i];
                        acc[1] += self.data[i + 1];
                        acc[2] += self.data[i + 2];
                    }
                }
                let o = (y * w + x) * 3;
                out.data[o..o + 3].copy_from_slice(&[acc[0] * norm, acc[1] * norm, acc[2] * norm]);
            }
        }
        out
    }

    /// Downsample so the long side is at most `long_side` pixels.
    pub fn fit(&self, long_side: usize) -> Rgb32 {
        let factor = self.width.max(self.height).div_ceil(long_side.max(1));
        self.downsample(factor.max(1))
    }

    /// [`Self::straighten`] for an image that isn't needed afterwards: nothing is copied when
    /// there's nothing to turn. A full scan is hundreds of megabytes, so each copy counts.
    pub fn into_straightened(self, degrees: f32) -> Rgb32 {
        if degrees.abs() < 1e-3 {
            return self;
        }
        self.straighten(degrees)
    }

    /// [`Self::crop`] in the image's own memory.
    pub fn into_cropped(mut self, r: Rect) -> Rgb32 {
        let r = r.clamp(self.width, self.height);
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        if (w, h) == (self.width, self.height) {
            return self;
        }
        // Rows only move toward the start, so none is overwritten before it's read.
        for y in 0..h {
            let src = ((r.top + y) * self.width + r.left) * 3;
            self.data.copy_within(src..src + w * 3, y * w * 3);
        }
        self.data.truncate(w * h * 3);
        self.data.shrink_to_fit();
        (self.width, self.height) = (w, h);
        self
    }

    pub fn crop(&self, r: Rect) -> Rgb32 {
        let r = r.clamp(self.width, self.height);
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        let mut out = Rgb32::new(w, h);
        for y in 0..h {
            let src = ((r.top + y) * self.width + r.left) * 3;
            out.data[y * w * 3..(y + 1) * w * 3].copy_from_slice(&self.data[src..src + w * 3]);
        }
        out
    }

    /// Mirror left-right (emulsion-up scans).
    pub fn flip_h(&self) -> Rgb32 {
        let mut out = self.clone();
        out.flip_h_in_place();
        out
    }

    pub fn flip_h_in_place(&mut self) {
        if self.width == 0 {
            return;
        }
        for row in self.data.chunks_exact_mut(self.width * 3) {
            row.as_chunks_mut::<3>().0.reverse();
        }
    }

    /// [`Self::rotate_cw`] for an image that isn't needed afterwards. A half turn and no turn
    /// happen in its own memory; a quarter turn needs a second image while it's made.
    pub fn into_rotated_cw(mut self, quarter_turns: u8) -> Rgb32 {
        match quarter_turns % 4 {
            0 => self,
            2 => {
                self.data.as_chunks_mut::<3>().0.reverse();
                self
            }
            q => self.rotate_cw(q),
        }
    }

    /// Rotate clockwise by `quarter_turns` × 90°.
    pub fn rotate_cw(&self, quarter_turns: u8) -> Rgb32 {
        match quarter_turns % 4 {
            0 => self.clone(),
            2 => {
                let mut out = self.clone();
                for (d, s) in out
                    .data
                    .as_chunks_mut::<3>()
                    .0
                    .iter_mut()
                    .zip(self.data.as_chunks::<3>().0.iter().rev())
                {
                    d.copy_from_slice(s);
                }
                out
            }
            q => {
                let (w, h) = (self.width, self.height);
                let mut out = Rgb32::new(h, w);
                for y in 0..h {
                    for x in 0..w {
                        // 90° cw: (x, y) -> (h-1-y, x); 270° cw: (x, y) -> (y, w-1-x)
                        let (nx, ny) = if q == 1 {
                            (h - 1 - y, x)
                        } else {
                            (y, w - 1 - x)
                        };
                        let s = (y * w + x) * 3;
                        let d = (ny * h + nx) * 3;
                        out.data[d..d + 3].copy_from_slice(&self.data[s..s + 3]);
                    }
                }
                out
            }
        }
    }
}

/// Run `f(start, part)` on parts of `data` on all cores; parts hold whole `unit`s, and
/// `start` is the index of a part's first element. For work that treats each element on its
/// own, so the result doesn't depend on the split. Runs in place where threads can't start.
pub fn for_each_part<T: Send>(data: &mut [T], unit: usize, f: impl Fn(usize, &mut [T]) + Sync) {
    /// Below this a thread costs more than it saves: a unit here is a pixel or a sample.
    const MIN_UNITS: usize = 16 * 1024;
    for_each_part_of(data, unit, MIN_UNITS, f)
}

/// [`for_each_part`] for units that each take real work, such as a tile to compress: a part
/// holds at least `min_units` of them, where `for_each_part` assumes a unit is a pixel.
pub fn for_each_part_of<T: Send>(
    data: &mut [T],
    unit: usize,
    min_units: usize,
    f: impl Fn(usize, &mut [T]) + Sync,
) {
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    for_each_part_among(data, unit, min_units, cores, f)
}

/// [`for_each_part_of`] for a given number of cores, so the split can be tested on any computer.
fn for_each_part_among<T: Send>(
    data: &mut [T],
    unit: usize,
    min_units: usize,
    cores: usize,
    f: impl Fn(usize, &mut [T]) + Sync,
) {
    let units = (data.len() / unit)
        .div_ceil(cores.max(1))
        .max(min_units.max(1));
    if units * unit >= data.len() {
        return f(0, data);
    }
    // This thread waits for the others, so they work at its priority.
    let priority = Priority::current();
    std::thread::scope(|scope| {
        for (i, part) in data.chunks_mut(units * unit).enumerate() {
            let f = &f;
            scope.spawn(move || {
                priority.adopt();
                f(i * units * unit, part)
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_part_of_a_scan_kept_in_16_bits_matches_the_whole_scan_straightened_and_cropped() {
        let (w, h) = (40, 30);
        let mut scan = Rgb32::new(w, h);
        for (i, v) in scan.data.iter_mut().enumerate() {
            *v = ((i * 37) % 101) as f32 / 101.0;
        }
        let kept = Scan16::new(&scan);
        assert_eq!(kept.bytes(), w * h * 3 * 2);
        let r = Rect {
            top: 4,
            bottom: 21,
            left: 7,
            right: 33,
        };
        for degrees in [0.0, 3.5, -8.0] {
            for factor in [1, 2, 3] {
                let want = scan.straighten(degrees).crop(r).downsample(factor);
                let got = kept.straightened_part(degrees, r, factor);
                assert_eq!((got.width, got.height), (want.width, want.height));
                for (a, b) in got.data.iter().zip(&want.data) {
                    assert!((a - b).abs() < 2.0 / 65535.0, "{degrees} {factor}: {a} {b}");
                }
            }
        }
        let nothing = Rect {
            top: 5,
            bottom: 5,
            left: 0,
            right: 9,
        };
        assert!(kept.straightened_part(0.0, nothing, 1).data.is_empty());
    }

    fn numbered(w: usize, h: usize) -> Rgb32 {
        let mut img = Rgb32::new(w, h);
        // Each channel its own value, so a pixel put together from two others would show.
        for (i, v) in img.data.iter_mut().enumerate() {
            *v = (i / 3) as f32 + (i % 3) as f32 / 4.0;
        }
        img
    }

    #[test]
    fn fit_keeps_thin_images_valid() {
        let wide = Rgb32::new(5000, 3).fit(1024);
        assert_eq!((wide.width, wide.height), (1000, 1));
        let tall = numbered(2, 9).downsample(4);
        assert_eq!((tall.width, tall.height), (1, 2));
        assert!(tall.data.iter().all(|v| v.is_finite()));
    }

    #[test]
    fn rotate_four_times_is_identity() {
        let img = numbered(3, 2);
        let r = img.rotate_cw(1).rotate_cw(1).rotate_cw(1).rotate_cw(1);
        assert_eq!(r.data, img.data);
        assert_eq!((img.rotate_cw(1).width, img.rotate_cw(1).height), (2, 3));
    }

    #[test]
    fn rotate_cw_moves_top_left_to_top_right() {
        let img = numbered(3, 2); // pixel 0 at top-left
        let r = img.rotate_cw(1);
        assert_eq!(r.get(r.width - 1, 0)[0], 0.0);
    }

    #[test]
    fn for_each_part_reaches_every_element_once_with_its_index() {
        for len in [0, 9, 3 * 100_000 + 3] {
            let mut data = vec![0usize; len];
            for_each_part(&mut data, 3, |start, part| {
                assert_eq!(part.len() % 3, 0);
                for (i, v) in part.iter_mut().enumerate() {
                    *v = start + i + 1;
                }
            });
            assert!(data.iter().enumerate().all(|(i, &v)| v == i + 1));
        }
    }

    #[test]
    fn parts_of_a_few_units_each_get_a_thread_and_keep_their_place() {
        // As few as one unit a part: a row of tiles, where every unit is real work.
        for len in [0, 1, 2, 7, 64] {
            let mut data = vec![0usize; len];
            for_each_part_of(&mut data, 1, 1, |start, part| {
                for (i, v) in part.iter_mut().enumerate() {
                    *v = start + i + 1;
                }
            });
            assert!(data.iter().enumerate().all(|(i, &v)| v == i + 1));
        }
        // On four cores, whatever this computer has: the parts are where they should be, each
        // of whole units, and there are as many as cores when the work is enough for them.
        for (len, unit, parts) in [(64, 1, 4), (63, 3, 4), (7, 1, 4), (6, 3, 2), (2, 1, 2)] {
            let mut data = vec![0usize; len];
            let started = std::sync::Mutex::new(Vec::new());
            for_each_part_among(&mut data, unit, 1, 4, |start, part| {
                assert_eq!(start % unit, 0);
                started.lock().unwrap().push(start);
                for (i, v) in part.iter_mut().enumerate() {
                    *v = start + i + 1;
                }
            });
            assert!(data.iter().enumerate().all(|(i, &v)| v == i + 1));
            assert_eq!(
                started.into_inner().unwrap().len(),
                parts,
                "{len} by {unit}"
            );
        }
    }

    #[test]
    fn working_in_place_gives_what_a_copy_gives() {
        let img = numbered(7, 5);
        let mut flipped = img.clone();
        flipped.flip_h_in_place();
        for y in 0..5 {
            for x in 0..7 {
                assert_eq!(flipped.get(x, y), img.get(6 - x, y));
            }
        }
        // A half turn in place puts each pixel opposite, whole.
        let half = img.clone().into_rotated_cw(2);
        for y in 0..5 {
            for x in 0..7 {
                assert_eq!(half.get(x, y), img.get(6 - x, 4 - y));
            }
        }
        for turns in 0..5 {
            let turned = img.clone().into_rotated_cw(turns);
            let copy = img.rotate_cw(turns);
            assert_eq!((turned.width, turned.height), (copy.width, copy.height));
            assert_eq!(turned.data, copy.data);
        }
        let rects = [
            Rect {
                left: 2,
                top: 1,
                right: 6,
                bottom: 4,
            },
            Rect {
                left: 0,
                top: 0,
                right: 7,
                bottom: 5,
            },
            Rect {
                left: 0,
                top: 3,
                right: 1,
                bottom: 5,
            },
            Rect {
                left: 5,
                top: 0,
                right: 99,
                bottom: 99,
            },
        ];
        for rect in rects {
            let cropped = img.clone().into_cropped(rect);
            let copy = img.crop(rect);
            assert_eq!((cropped.width, cropped.height), (copy.width, copy.height));
            assert_eq!(cropped.data, copy.data);
        }
        assert_eq!(img.clone().into_straightened(0.0).data, img.data);
        assert_eq!(
            img.clone().into_straightened(3.0).data,
            img.straighten(3.0).data
        );
    }

    #[test]
    fn flip_twice_is_identity() {
        let img = numbered(4, 3);
        assert_eq!(img.flip_h().flip_h().data, img.data);
        assert_eq!(img.flip_h().get(3, 0)[0], 0.0);
    }

    #[test]
    fn straighten_zero_is_identity_and_small_angle_keeps_center() {
        let img = numbered(9, 7);
        assert_eq!(img.straighten(0.0).data, img.data);
        let r = img.straighten(3.0);
        assert_eq!((r.width, r.height), (9, 7));
        assert!((r.get(4, 3)[0] - img.get(4, 3)[0]).abs() < 1e-3);
    }

    #[test]
    fn straightening_on_all_cores_gives_each_pixel_what_one_core_would() {
        // Large enough to be split into parts, and not a whole number of them.
        let (w, h) = (301, 233);
        let mut img = numbered(w, h);
        for v in &mut img.data {
            *v = (*v * 0.37).sin();
        }
        let turn = (-2.3f32).to_radians().sin_cos();
        let straight = img.straighten(-2.3);
        assert_eq!((straight.width, straight.height), (w, h));
        for y in 0..h {
            for x in 0..w {
                assert_eq!(straight.get(x, y), img.turned(x, y, turn), "at {x}, {y}");
            }
        }
    }

    #[test]
    fn cubic_weights_add_up_to_one_and_keep_a_sample_as_it_is() {
        assert_eq!(catmull_rom(0.0), [0.0, 1.0, 0.0, 0.0]);
        assert_eq!(catmull_rom(1.0), [0.0, 0.0, 1.0, 0.0]);
        for t in [0.1, 0.25, 0.5, 0.9] {
            let weights = catmull_rom(t);
            assert!((weights.iter().sum::<f32>() - 1.0).abs() < 1e-6, "{t}");
            // The outer samples pull against the inner ones: that's what keeps the slope.
            assert!(weights[0] < 0.0 && weights[3] < 0.0, "{t}");
        }
    }

    #[test]
    fn a_straightened_ramp_is_the_ramp_at_the_point_each_pixel_comes_from() {
        // A value that rises evenly across the image: any filter whose weights are centered
        // on the point passes through it exactly, so this shows which pixels the weights go
        // to. That the weights are the cubic's is for the two tests around this one.
        let (w, h) = (60, 40);
        let mut img = Rgb32::new(w, h);
        let ramp = |x: f32, y: f32| 0.2 + 0.01 * x + 0.004 * y;
        for y in 0..h {
            for x in 0..w {
                let v = ramp(x as f32, y as f32);
                img.data[(y * w + x) * 3..][..3].copy_from_slice(&[v, v * 0.5, v * 0.25]);
            }
        }
        let degrees = 4.0f32;
        let (s, c) = degrees.to_radians().sin_cos();
        let (cx, cy) = ((w as f32 - 1.0) / 2.0, (h as f32 - 1.0) / 2.0);
        let straight = img.straighten(degrees);
        // Away from the border, where the image's own edge pixels stand in for what's past it.
        for y in 8..h - 8 {
            for x in 8..w - 8 {
                let (dx, dy) = (x as f32 - cx, y as f32 - cy);
                let v = ramp(c * dx + s * dy + cx, -s * dx + c * dy + cy);
                let px = straight.get(x, y);
                for (got, want) in px.iter().zip([v, v * 0.5, v * 0.25]) {
                    assert!((got - want).abs() < 1e-5, "at {x}, {y}: {px:?}, {v}");
                }
            }
        }
    }

    #[test]
    fn straightening_an_image_a_few_pixels_wide_stays_within_its_values() {
        // Narrower than the four pixels the cubic reads across: the image's own edge pixels
        // stand in for the rest, and no value leaves the range the image has.
        for (w, h) in [(1, 1), (1, 5), (5, 1), (2, 2), (3, 2), (2, 7), (4, 4)] {
            let mut img = Rgb32::new(w, h);
            for (i, v) in img.data.iter_mut().enumerate() {
                *v = 0.1 + 0.8 * ((i * 7) % 11) as f32 / 10.0;
            }
            for degrees in [0.5, -3.0, 10.0, 45.0] {
                let straight = img.straighten(degrees);
                assert_eq!((straight.width, straight.height), (w, h));
                let in_range = |v: &f32| (0.1 - 1e-6..=0.9 + 1e-6).contains(v);
                assert!(
                    straight.data.iter().all(in_range),
                    "{w} by {h} at {degrees}"
                );
            }
        }
    }

    #[test]
    fn straightening_a_hard_edge_adds_no_value_beyond_its_two_sides() {
        // Film base against a holder: a cubic alone would dip under the dark side and rise
        // over the bright one.
        let (w, h) = (50, 50);
        let mut img = Rgb32::new(w, h);
        for y in 0..h {
            for x in 0..w {
                let v = if x < w / 2 { 0.0 } else { 1.0 };
                img.data[(y * w + x) * 3..][..3].copy_from_slice(&[v; 3]);
            }
        }
        let straight = img.straighten(7.0);
        assert!(straight.data.iter().all(|v| (0.0..=1.0).contains(v)));
        // The edge is still there, and still sharp: few pixels lie between the two sides.
        let between = straight.pixels().filter(|px| px[0] > 0.02 && px[0] < 0.98);
        assert!(between.count() < 3 * h);
    }

    /// Ripples a few pixels long, the finest detail a scan holds.
    fn fine_ripples(w: usize, h: usize) -> Rgb32 {
        let mut img = Rgb32::new(w, h);
        for y in 0..h {
            for x in 0..w {
                let v = 0.5 + 0.2 * (x as f32 * 1.1).sin() * (y as f32 * 0.9).cos();
                img.data[(y * w + x) * 3..][..3].copy_from_slice(&[v; 3]);
            }
        }
        img
    }

    #[test]
    fn straightening_there_and_back_keeps_fine_detail() {
        let (w, h) = (160, 120);
        let img = fine_ripples(w, h);
        let back = img.straighten(1.5).straighten(-1.5);
        let (mut error, mut count) = (0.0f64, 0);
        for y in 20..h - 20 {
            for x in 20..w - 20 {
                error += f64::from(back.get(x, y)[0] - img.get(x, y)[0]).powi(2);
                count += 1;
            }
        }
        let rms = (error / f64::from(count)).sqrt();
        // The ripples are 0.1 in rms. The cubic leaves 0.007 of error, where a blend of the
        // nearest 2 by 2 pixels would leave 0.029.
        assert!(rms < 0.012, "rms error {rms}");
    }

    #[test]
    fn nrect_roundtrips_and_clamps() {
        let r = NRect {
            x0: 0.25,
            y0: 0.5,
            x1: 0.75,
            y1: 1.0,
        }
        .to_pixels(400, 200);
        assert_eq!(
            r,
            Rect {
                top: 100,
                bottom: 200,
                left: 100,
                right: 300
            }
        );
        let tiny = NRect {
            x0: 0.99,
            y0: 0.99,
            x1: 0.99,
            y1: 0.99,
        }
        .to_pixels(10, 10);
        assert!(tiny.right > tiny.left && tiny.bottom > tiny.top && tiny.right <= 10);
    }

    #[test]
    fn downsample_averages() {
        let mut img = Rgb32::new(2, 2);
        img.data = vec![0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 2.0, 2.0, 2.0, 3.0, 3.0, 3.0];
        assert_eq!(img.downsample(2).data, vec![1.5, 1.5, 1.5]);
    }
}

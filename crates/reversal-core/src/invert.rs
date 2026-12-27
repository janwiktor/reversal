// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0. If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Density-model inversion.
//!
//! Per channel c, with transmittance T relative to the film base:
//!   D  = -log10(T / T_base)                      density above base
//!   E  = equivalent green density of D           per-frame gray curve for red and blue
//!   E' = crosstalk and toe corrections of E      fixed, in density
//!   L  = minus_black(10^((E' - anchor) / gamma), k) / (1 - k) · 2^offsets    scene-linear positive
//! A neutral scene patch lands on the gray curve, so its three E are equal and it stays
//! neutral at every density. `anchor` sets exposure from the frame's highlights and
//! average density; `k` is a color frame's black point, a share of its darkest light, which
//! `minus_black` subtracts, rolling off what lies darker instead of clipping it;
//! `offsets` hold the exposure and color balance sliders. A small
//! saturation step follows.
//!
//! Black and white film has one silver image, which blocks every color about equally, so it
//! needs no gray curves or crosstalk: the three densities above base are averaged into one
//! `E`, and the positive is that one value in all three channels.
//!
//! Geometry: scan → straighten → crop → invert → mirror → quarter turns.
//! Regions (crop, analysis area, base sample) are normalized scan coordinates.

use serde::{Deserialize, Serialize};

use crate::image::{for_each_part, NRect, Rgb32, Scan16};
use crate::render::{Look, Tone};

/// Film gamma assumed when turning density into scene log exposure; sets scene contrast.
pub const GAMMA_REF: f32 = 0.7;
/// Version of the conversion model. Bump when the inversion, `BASE_SATURATION`, the
/// DNG's stored scale or the tone curve change, since old settings then render differently.
pub const MODEL_VERSION: u32 = 9;
/// Built-in saturation (linear, around Rec.2020 luminance). Fitted together with `CROSSTALK`,
/// which adds chroma of its own.
pub const BASE_SATURATION: f32 = 0.97;
/// Slider ±100 ranges.
pub const EXPOSURE_EV_RANGE: f32 = 3.0;
pub const BALANCE_EV_RANGE: f32 = 0.6;
/// Factor the analysis image is downsampled by.
pub const ANALYSIS_FACTOR: usize = 4;
const REC2020_LUMA: [f32; 3] = [0.2627, 0.6780, 0.0593];

/// Pixels at or above this are light through holes or gaps, not film.
const CLIPPED: f32 = 0.9;
/// Share of each side of the scan, centered, measured when nobody draws an area: clear of
/// holders and rebates on a framed scan. Tested at 70–95% against reference scans; 95%
/// takes in holders.
pub const DEFAULT_AREA_PERCENT: f32 = 85.0;

/// A film holder blocks the light, so it reads far denser than film: above this green density,
/// connected to the scan's edge. Picture this dense sits inside the frame, and at 1.0 real picture
/// joined the holder on two of 44 tested frames.
const HOLDER_DENSITY: f32 = 1.2;
/// Grid the holder is searched on, in analysis pixels. Each cell reads its median, so grain can't
/// break up the holder.
const HOLDER_CELL: usize = 4;
/// Margin around the holder, as a share of the scan's long side: its soft edge passes through
/// every density and would otherwise mislead the gray fit.
const HOLDER_MARGIN: f32 = 0.013;
/// Share of each side, centered, that no holder reaches. Dense cells in there are picture that
/// happens to touch the edge, as on a scan cropped into the picture, so nothing counts as holder.
const HOLDER_CLEAR_CENTER: f32 = 0.5;

/// Starting gray curves (bend, slope) for red and blue: the average of the curves fitted to
/// 71 frames from 27 cameras. Each frame's fit is pulled toward these by `GRAY_PULL`.
const GRAY_PRIOR: [[f32; 2]; 2] = [[-0.0520, 0.8481], [0.1701, 0.9823]];
const GRAY_PULL: f32 = 0.003;
/// Pixels within this density of the curve count as gray. The band narrows over the
/// iterations, so a frame dominated by one color can't capture the fit early on.
const GRAY_BANDS: [f32; 5] = [0.15, 0.10, 0.07, 0.05, 0.04];
/// Below this green density the film toe and any error in the base dominate.
const GRAY_MIN_DENSITY: f32 = 0.15;
const GRAY_BIN_EDGES: [f32; 19] = [
    0.15, 0.2, 0.25, 0.3, 0.35, 0.4, 0.45, 0.5, 0.55, 0.6, 0.7, 0.8, 0.9, 1.0, 1.1, 1.2, 1.3, 1.45,
    1.7,
];
const GRAY_MIN_BIN_PIXELS: usize = 40;
/// Bins count equally: each density range is its own evidence for gray, however many
/// pixels of it a scene happens to contain.
const GRAY_BIN_WEIGHT: f32 = 0.25;
/// Right beside the base, red density starts later than green's and blue's earlier on some films,
/// so a curve may also step to one side there. The step is complete to 95% at three times this
/// green density, the first the fit sees.
const GRAY_STEP_DENSITY: f32 = 0.05;
/// From this green density on the step counts as complete: 1 − e^−8 of it.
const GRAY_STEP_REACH: f32 = 8.0 * GRAY_STEP_DENSITY;
/// Pull of the step toward none.
const GRAY_STEP_PULL: f32 = 0.03;
/// How far the red and the blue curve may step, in density. Free to step either way, the fit made
/// color worse on 18 of 23 frames from one camera.
const GRAY_STEP_RANGES: [[f32; 2]; 2] = [[-0.04, 0.0], [0.0, 0.04]];
/// The least a curve rises at the base, with its step and without it. A flatter one would turn grain
/// in the deepest shadows into large differences in color, and a falling one couldn't be inverted.
const GRAY_MIN_SLOPE: f32 = 0.2;
/// Rounds at the end of the search that fit the step. From the first round on, it can lead the
/// search away from gray, as on a scan made with light filtered against the orange mask.
const GRAY_STEP_ROUNDS: usize = 2;

/// Density crosstalk between the dye layers and the sensor, fitted to frames from 27 cameras
/// and to color charts: fitted without any one camera, it comes out the same. Rows give new
/// E_r - E_g, E_b - E_g and the green shift from the old differences.
/// Neutrals have zero differences, so they pass unchanged.
const CROSSTALK: [[f32; 2]; 3] = [[1.2493, 0.1800], [-0.0064, 1.6991], [0.1645, -0.1247]];

/// Film base search: cells along the scan's long side, and how much a cell may vary and still
/// count as even, as a share of its median: between its pixels' 10th and 90th percentiles, or on
/// grainy film between the means of its quarters.
const BASE_CELLS_LONG_SIDE: usize = 150;
const BASE_CELL_SPREAD: f32 = 0.05;
/// On grainy film the means of a cell's quarters may also differ by this many times the grain
/// left in such a mean: four means of pure noise span about twice that.
const BASE_GRAIN_RANGE: f32 = 6.0;
/// The most grain a pixel of clear film is taken to have, as a share of its level: beyond it
/// the variation is picture texture. The coarsest film scanned so far has 0.06.
const BASE_MAX_GRAIN: f32 = 0.08;
/// Cells this small, in pixels a side, are too few pixels to measure grain in, and a patch
/// judged by its grain is at least this many cells thick.
const BASE_MIN_GRAINY_CELL: usize = 4;
const BASE_MIN_GRAINY_THICKNESS: usize = 2;
/// How much brighter than the next even cells a small bright patch must be, as density, to be
/// taken for light through a hole and not film: clear film is at least this dense.
const BASE_LIGHT_DENSITY: f32 = 0.1;
/// How many cells around such a patch are looked at for the film a hole is punched in.
const BASE_LIGHT_REACH: usize = 3;
/// Clear film lies within this share of a high percentile of the even cells' levels.
const BASE_LEVEL_PERCENTILE: f32 = 98.0;
const BASE_LEVEL_RANGE: f32 = 0.93;
/// Share of each side counted as the film's edge, and how much of a side a patch must span
/// there, or inside the scan, to be taken for clear film.
const BASE_EDGE_BAND: f32 = 0.15;
const BASE_MIN_EDGE_SHARE: f32 = 0.08;
const BASE_MIN_GAP_SHARE: f32 = 0.5;
/// The same at the film's edge when cells are judged by their quarters, which smooth picture
/// passes too: a patch of that is short, and a film edge runs along the frame.
const BASE_MIN_GRAINY_EDGE_SHARE: f32 = 0.25;
/// Nothing on film lets through more light than its base, so a base darker than the picture was
/// misread: a patch of even picture, or falloff at the scan's edge. No channel of the base may fall
/// more than `BASE_FLOOR_MARGIN` in density below this percentile of the measured film's light.
/// The margin keeps a base read right where it is: clear film in the measured area, with its
/// grain, reaches a little past the base's median.
const BASE_FLOOR_PERCENTILE: f32 = 99.0;
const BASE_FLOOR_MARGIN: f32 = 0.05;
/// Fewer measured pixels than this say too little for a floor.
const BASE_FLOOR_MIN_PIXELS: usize = 1000;
/// A frame's base this far from its roll's, as a share in any channel, deserves a look: frames
/// of a roll scanned alike stayed within 2%, unless something was misread.
const ROLL_BASE_TOLERANCE: f32 = 0.06;
/// How far [`demosaic_gains`] sets red and blue from green, at most. Film bases measured so far need
/// 0.6 to 3.3. A base read far outside that is a mistake, or a light that some channel hardly
/// sees, where a larger gain would only cost the others precision.
const DEMOSAIC_GAIN_LIMIT: f32 = 4.0;

/// Film type detection works on cells of this many analysis pixels a side: grain and lens color
/// fringes average out, scene color doesn't.
const FILM_CELL: usize = 4;
/// Density bins of the detection's median gray curve, from `FILM_MIN_DENSITY` up, and the cells a
/// bin needs to count. They reach below the base: when no clear film shows, the base is a guess
/// from the picture, and on black and white that moves every channel alike.
const FILM_MIN_DENSITY: f32 = -1.0;
const FILM_BIN_WIDTH: f32 = 0.05;
const FILM_BIN_COUNT: usize = 60;
const FILM_MIN_BIN_CELLS: usize = 40;
/// Bins a frame must fill to show how its channels rise together: a few flat patches can't.
const FILM_MIN_BINS: usize = 6;
/// Black and white when 90% of cells lie this close to the frame's own gray curve, in density.
/// On 220 scans from two cameras, black and white reached 0.011 and color started at 0.0197.
const FILM_BW_SPREAD: f32 = 0.02;
/// ...and red density rises with green at a slope this close to 1: silver blocks every color
/// about equally. Black and white read 1.000–1.024, color 0.67–0.93, also on near-gray scenes.
const FILM_BW_RED_SLOPE: f32 = 0.05;

/// Exposure anchor = mean of the 99th percentile and the average of E_g, plus this. Color film
/// takes less, to stay as bright with its black point subtracted.
const ANCHOR_OFFSET_COLOR: f32 = 0.0777;
const ANCHOR_OFFSET_BW: f32 = 0.1027;
/// Black point of a color frame: this share of its darkest light is subtracted from every
/// channel, in linear light, and light darker than the frame's darkest picture rolls off toward
/// 0 (see [`minus_black`]). Film base is black only for a frame with deep shadows, so counting
/// from it leaves most frames without black. The whole of the darkest light matched reference
/// scans worse in brightness (22 frames, 6 rolls).
const BLACK_SHARE: f32 = 0.5;
/// A frame's darkest light is that of this percentile of E_g, bare film left out.
const BLACK_PERCENTILE: f32 = 0.5;
/// Density above base under which film counts as bare, and says nothing about the scene.
const BARE_FILM_DENSITY: f32 = 0.03;
/// Shared film toe, expanded near the base: E' = E - amount · exp(-max(E, floor) / scale).
const TOE_AMOUNT: f32 = 0.3;
const TOE_SCALE: f32 = 0.35;
const TOE_FLOOR: f32 = -0.3;

/// Which kind of negative a frame is, and so which conversion it gets.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Film {
    /// Color negative: three dye layers under an orange mask.
    #[default]
    Color,
    /// Black and white negative: one silver image.
    Bw,
}

/// Manual overrides for the automatic analysis. `None` = the automatic choice.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Hints {
    /// Film type; `None` detects it.
    pub film: Option<Film>,
    /// Image area used to measure density range and balance.
    pub analysis: Option<NRect>,
    /// Size of the centered image area when `analysis` isn't drawn, in percent of each side.
    pub area_percent: Option<f32>,
    /// Unexposed film (rebate) to read the film base from.
    pub base: Option<NRect>,
    /// A film base measured elsewhere, as for a whole roll. `base` wins over this.
    pub base_rgb: Option<[f32; 3]>,
}

/// Red or blue density as a function of green density for a neutral:
/// `D = bend · g² + slope · g + step · (1 − e^(−g / 0.05))` up to `top`, a straight tangent above,
/// through the base.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct GrayCurve {
    pub bend: f32,
    pub slope: f32,
    pub top: f32,
    /// How far the curve moves to one side beside the base, in density.
    #[serde(default)]
    pub step: f32,
}

/// Share of a gray curve's step that is done at green density `g`.
fn step_share(g: f32) -> f32 {
    1.0 - (-g.clamp(0.0, GRAY_STEP_REACH) / GRAY_STEP_DENSITY).exp()
}

impl GrayCurve {
    fn value(&self, g: f32) -> f32 {
        (self.bend * g + self.slope) * g + self.step * step_share(g)
    }

    /// Green density of a neutral with density `d` in this channel.
    #[inline]
    pub fn equivalent(&self, d: f32) -> f32 {
        // A falling curve must stay invertible: stop short of its turning point. One that falls
        // from the base on, which only an edited settings file can hold, is straight throughout.
        let top = if self.bend < 0.0 {
            self.top.min(0.9 * -self.slope / (2.0 * self.bend))
        } else {
            self.top
        }
        .max(0.0);
        let rate = |g: f32| (1.0 / (self.bend * g + self.slope).max(1e-3)).clamp(0.6, 1.6);
        let end = self.value(top);
        if d < 0.0 {
            d * rate(top / 20.0)
        } else if d > end {
            top + (d - end) * rate(1.9 * top)
        } else {
            // Past the step, the curve is the quadratic moved by it. Its root, in the form that
            // stays stable as bend → 0:
            let moved = (d - self.step * step_share(GRAY_STEP_REACH)).max(0.0);
            let root = (self.slope * self.slope + 4.0 * self.bend * moved)
                .max(0.0)
                .sqrt();
            let g = 2.0 * moved / (self.slope + root).max(1e-6);
            if self.step == 0.0 || g >= GRAY_STEP_REACH {
                g
            } else {
                self.solve_step(d, g, top)
            }
        }
    }

    /// Green density up to `top` where the curve reaches `d`, by Newton's method from `g`, its value
    /// with the step complete. It stays between densities known to be too low and too high, so it
    /// settles on any curve that rises, however flat.
    fn solve_step(&self, d: f32, g: f32, top: f32) -> f32 {
        let (mut low, mut high) = (0.0, top);
        let mut g = g.clamp(low, high);
        for _ in 0..40 {
            let over = self.value(g) - d;
            if over > 0.0 {
                high = g;
            } else {
                low = g;
            }
            let step_rise = self.step / GRAY_STEP_DENSITY * (-g / GRAY_STEP_DENSITY).exp();
            let mut next = g - over / (2.0 * self.bend * g + self.slope + step_rise);
            if !(low..=high).contains(&next) {
                next = 0.5 * (low + high);
            }
            let moved = (next - g).abs();
            g = next;
            if moved < 1e-7 {
                break;
            }
        }
        g
    }
}

/// A gray curve ready to turn many densities into equivalent ones: solving its step for every
/// pixel would make a conversion half as long again, so that part is read from a table.
struct GrayInverse {
    curve: GrayCurve,
    /// Density the table reaches up to; 0 without a step.
    reach: f32,
    /// [`GrayCurve::equivalent`] at even steps from 0 to `reach`.
    table: [f32; Self::CELLS + 1],
}

impl GrayInverse {
    const CELLS: usize = 512;

    fn new(curve: GrayCurve) -> Self {
        let reach = if curve.step == 0.0 {
            0.0
        } else {
            curve.value(curve.top.min(GRAY_STEP_REACH)).max(0.0)
        };
        GrayInverse {
            curve,
            reach,
            table: std::array::from_fn(|i| curve.equivalent(reach * i as f32 / Self::CELLS as f32)),
        }
    }

    #[inline]
    fn equivalent(&self, d: f32) -> f32 {
        if d <= 0.0 || d >= self.reach {
            return self.curve.equivalent(d);
        }
        let at = d / self.reach * Self::CELLS as f32;
        let i = (at as usize).min(Self::CELLS - 1);
        self.table[i] + (self.table[i + 1] - self.table[i]) * (at - i as f32)
    }
}

/// Automatic estimate for one frame.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Estimate {
    /// Which conversion the frame gets: the detected film type, or the one chosen. Settings from
    /// before black and white were all color.
    #[serde(default)]
    pub film: Film,
    /// Linear camera RGB of the unexposed film base.
    pub base_rgb: [f32; 3],
    /// Where the base was read from.
    pub base_area: NRect,
    /// Part of the scan the gray curves and exposure were measured on.
    pub area: NRect,
    /// Gray curves of the red and blue layers. Black and white doesn't use them.
    #[serde(alias = "grey")]
    pub gray: [GrayCurve; 2],
    /// Density of `E'` that maps to linear 1.0.
    pub anchor: f32,
    /// Light of the frame's darkest picture, with the anchor's at 1. [`BLACK_SHARE`] of it is
    /// subtracted. 0 for black and white, which counts black from the film base.
    #[serde(default)]
    pub black: f32,
}

/// User adjustments. Sliders run −100…+100 with 0 = the automatic result.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Adjust {
    pub exposure: f32,
    pub contrast: f32,
    /// Tone curve sliders, see [`Tone`].
    pub blacks: f32,
    pub shadows: f32,
    pub highlights: f32,
    pub whites: f32,
    /// Profile the DNG opens with.
    pub look: Look,
    /// + warmer (yellow), − cooler (blue). Color film only, like `tint` and `saturation`.
    pub temperature: f32,
    /// + magenta, − green.
    pub tint: f32,
    /// On top of [`BASE_SATURATION`]; −100 = black and white.
    pub saturation: f32,
    /// Fine rotation in degrees, clockwise positive.
    pub straighten: f32,
    /// Output crop; `None` keeps the whole scan.
    pub crop: Option<NRect>,
    /// Mirror left-right (emulsion-up scans), applied before `rotate`.
    pub flip_h: bool,
    /// Clockwise quarter turns.
    pub rotate: u8,
}

impl Default for Adjust {
    fn default() -> Self {
        Adjust {
            exposure: 0.0,
            contrast: 0.0,
            blacks: 0.0,
            shadows: 0.0,
            highlights: 0.0,
            whites: 0.0,
            look: Look::default(),
            temperature: 0.0,
            tint: 0.0,
            saturation: 0.0,
            straighten: 0.0,
            crop: None,
            flip_h: false,
            rotate: 0,
        }
    }
}

impl Adjust {
    /// These adjustments with the tone of `from`, and its color too if `color`: what the
    /// Develop sliders and the profile set. Straightening, the crop, the flip and the turns
    /// stay: they belong to the frame, not to how it's developed. Black and white film has
    /// no color to give, so its frames pass `color` as false and the others keep theirs.
    pub fn with_develop_of(&self, from: &Adjust, color: bool) -> Adjust {
        let colored = if color { from } else { self };
        // Every field is named, so a new one has to be given a side here.
        Adjust {
            exposure: from.exposure,
            contrast: from.contrast,
            blacks: from.blacks,
            shadows: from.shadows,
            highlights: from.highlights,
            whites: from.whites,
            look: from.look,
            temperature: colored.temperature,
            tint: colored.tint,
            saturation: colored.saturation,
            straighten: self.straighten,
            crop: self.crop,
            flip_h: self.flip_h,
            rotate: self.rotate,
        }
    }

    /// Exposure as a log2 gain.
    fn exposure_ev(&self) -> f32 {
        self.exposure / 100.0 * EXPOSURE_EV_RANGE
    }

    /// Per-channel log2 gains from exposure, temperature and tint.
    fn gains_ev(&self) -> [f32; 3] {
        let e = self.exposure_ev();
        let t = self.temperature / 100.0 * BALANCE_EV_RANGE;
        let g = self.tint / 100.0 * BALANCE_EV_RANGE;
        [e + t + g / 2.0, e - g, e - t + g / 2.0]
    }

    pub fn tone(&self) -> Tone {
        Tone {
            contrast: self.contrast,
            blacks: self.blacks,
            shadows: self.shadows,
            highlights: self.highlights,
            whites: self.whites,
        }
    }

    pub fn saturation_gain(&self) -> f32 {
        BASE_SATURATION * (1.0 + self.saturation.clamp(-100.0, 100.0) / 100.0)
    }
}

/// A matched value can be selected again after returning to a local reading.
/// Only the active choice in Hints participates in the conversion.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct RollMatch {
    pub rgb: [f32; 3],
    pub custom: Option<NRect>,
}

/// A frame's measurements and adjustments; serialized into the DNG's XMP. They reproduce
/// the conversion only under the same `model`.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Settings {
    /// [`MODEL_VERSION`] these settings were made with; 0 = before versioning.
    #[serde(default)]
    pub model: u32,
    pub estimate: Estimate,
    #[serde(default)]
    pub hints: Hints,
    #[serde(default)]
    pub adjust: Adjust,
    /// The last custom crop, kept while another crop is in use so it can be picked again.
    /// It never affects the conversion, and it stays out of the DNG.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_crop: Option<NRect>,
    /// Like the last custom crop, kept in the sidecar only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub roll: Option<RollMatch>,
}

impl Settings {
    pub fn new(estimate: Estimate, adjust: Adjust) -> Self {
        Settings {
            model: MODEL_VERSION,
            estimate,
            hints: Hints::default(),
            adjust,
            custom_crop: None,
            roll: None,
        }
    }
}

fn percentile(values: &mut [f32], p: f32) -> f32 {
    if values.is_empty() {
        return 0.0;
    }
    let k = ((p / 100.0) * (values.len() - 1) as f32).round() as usize;
    let (_, v, _) = values.select_nth_unstable_by(k, |a, b| a.total_cmp(b));
    *v
}

fn median(values: &mut [f32]) -> f32 {
    percentile(values, 50.0)
}

#[inline]
fn density_above_base(v: f32, base: f32) -> f32 {
    -(v / base).max(1e-6).log10()
}

fn channel_medians(img: &Rgb32) -> [f32; 3] {
    [0, 1, 2].map(|c| median(&mut img.pixels().map(|p| p[c]).collect::<Vec<_>>()).max(1e-4))
}

/// Clipped pixels and their surroundings, which catch glare from holes and gaps.
fn near_clipped(small: &Rgb32) -> Vec<bool> {
    let (w, h) = (small.width, small.height);
    let clipped = small
        .pixels()
        .map(|p| p[0].max(p[1]).max(p[2]) >= CLIPPED)
        .collect();
    dilate(clipped, w, h, w.max(h) / 200)
}

/// Grows a mask by `reach` pixels in each direction, as a square.
fn dilate(mut out: Vec<bool>, w: usize, h: usize, reach: usize) -> Vec<bool> {
    for horizontal in [true, false] {
        let src = out.clone();
        let (lines, len) = if horizontal { (h, w) } else { (w, h) };
        for line in 0..lines {
            let at = |i: usize| {
                if horizontal {
                    line * w + i
                } else {
                    i * w + line
                }
            };
            let mut until = 0;
            // Forward sweep marks what follows a clipped pixel, backward what precedes it.
            for i in 0..len {
                if src[at(i)] {
                    until = i + reach + 1;
                }
                out[at(i)] |= i < until;
            }
            let mut until = len;
            for i in (0..len).rev() {
                if src[at(i)] {
                    until = i.saturating_sub(reach);
                }
                out[at(i)] |= i >= until;
            }
        }
    }
    out
}

/// Pixels of the film holder, with a margin around it, on an image from [`analysis_image`]: cells
/// denser than any film, connected to the scan's edge, so dense picture inside the frame stays.
/// `None` when the scan shows no holder, or the cells reach its center and so aren't a holder.
pub fn holder_pixels(small: &Rgb32, base_rgb: [f32; 3]) -> Option<Vec<bool>> {
    let (w, h) = (small.width, small.height);
    let (cols, rows) = (w / HOLDER_CELL, h / HOLDER_CELL);
    if cols == 0 || rows == 0 {
        return None;
    }
    // Density above base as a level: green below this is denser than the limit.
    let limit = base_rgb[1] * 10f32.powf(-HOLDER_DENSITY);
    let mut greens = Vec::with_capacity(HOLDER_CELL * HOLDER_CELL);
    let mut dense = vec![false; cols * rows];
    for row in 0..rows {
        for col in 0..cols {
            greens.clear();
            for y in row * HOLDER_CELL..(row + 1) * HOLDER_CELL {
                for x in col * HOLDER_CELL..(col + 1) * HOLDER_CELL {
                    greens.push(small.get(x, y)[1]);
                }
            }
            dense[row * cols + col] = median(&mut greens) < limit;
        }
    }
    let mut reached = vec![false; cols * rows];
    let mut stack: Vec<usize> = (0..cols * rows)
        .filter(|&i| {
            let (row, col) = (i / cols, i % cols);
            dense[i] && (row == 0 || col == 0 || row + 1 == rows || col + 1 == cols)
        })
        .collect();
    while let Some(i) = stack.pop() {
        if std::mem::replace(&mut reached[i], true) {
            continue;
        }
        let (row, col) = (i / cols, i % cols);
        if row > 0 && dense[i - cols] && !reached[i - cols] {
            stack.push(i - cols);
        }
        if row + 1 < rows && dense[i + cols] && !reached[i + cols] {
            stack.push(i + cols);
        }
        if col > 0 && dense[i - 1] && !reached[i - 1] {
            stack.push(i - 1);
        }
        if col + 1 < cols && dense[i + 1] && !reached[i + 1] {
            stack.push(i + 1);
        }
    }
    if !reached.contains(&true) {
        return None;
    }
    let center = NRect::centered(HOLDER_CLEAR_CENTER).to_pixels(cols, rows);
    let in_center = (center.top..center.bottom)
        .any(|row| (center.left..center.right).any(|col| reached[row * cols + col]));
    if in_center {
        return None;
    }
    let mut mask = vec![false; w * h];
    for row in 0..rows {
        for col in 0..cols {
            if reached[row * cols + col] {
                for y in row * HOLDER_CELL..(row + 1) * HOLDER_CELL {
                    mask[y * w + col * HOLDER_CELL..y * w + (col + 1) * HOLDER_CELL].fill(true);
                }
            }
        }
    }
    let margin = (w.max(h) as f32 * HOLDER_MARGIN).round() as usize;
    Some(dilate(mask, w, h, HOLDER_CELL + margin))
}

/// The pixels of [`holder_pixels`] as rectangles, for showing what the analysis ignores.
pub fn holder_areas(small: &Rgb32, base_rgb: [f32; 3]) -> Vec<NRect> {
    let Some(mask) = holder_pixels(small, base_rgb) else {
        return Vec::new();
    };
    let (w, h) = (small.width, small.height);
    let mut done = Vec::new();
    // Runs of the row above, as (left, right, top), which continue while a row repeats them.
    let mut open: Vec<(usize, usize, usize)> = Vec::new();
    for y in 0..=h {
        let mut runs = Vec::new();
        if y < h {
            let line = &mask[y * w..(y + 1) * w];
            let mut x = 0;
            while x < w {
                if line[x] {
                    let left = x;
                    while x < w && line[x] {
                        x += 1;
                    }
                    runs.push((left, x));
                } else {
                    x += 1;
                }
            }
        }
        let mut next = Vec::with_capacity(runs.len());
        for &(left, right, top) in &open {
            if runs.contains(&(left, right)) {
                next.push((left, right, top));
            } else {
                let rect = crate::image::Rect {
                    left,
                    top,
                    right,
                    bottom: y,
                };
                done.push(NRect::from_pixels(rect, w, h));
            }
        }
        for &(left, right) in &runs {
            if !next.iter().any(|&(l, r, _)| (l, r) == (left, right)) {
                next.push((left, right, y));
            }
        }
        open = next;
    }
    done
}

/// A film base read from one scan.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BaseReading {
    /// Linear camera RGB of the film base.
    pub rgb: [f32; 3],
    /// Where it was read: one even patch, free of holes, markings and picture.
    pub area: NRect,
    /// False when no patch looked like clear film, or [`read_base`] found the patch darker than
    /// the picture, so the value is only a best guess.
    pub found: bool,
    /// The light through the thinnest film in the measured area, per channel, that [`read_base`]
    /// checks the base against. `None` when too little film was measured, and from
    /// [`detect_base`], which measures no picture.
    pub picture: Option<[f32; 3]>,
    /// Whether it was read around light through holes that didn't clip, and the film beside the
    /// holes was at its level.
    around_holes: bool,
}

/// Largest rectangle of set cells in a grid, as (left, top, right, bottom) with exclusive
/// ends: for each row, the tallest bars ending there, walked with a stack of rising bars.
fn largest_rect(cells: &[bool], cols: usize, rows: usize) -> Option<(usize, usize, usize, usize)> {
    let mut heights = vec![0usize; cols + 1];
    let mut best = None;
    let mut best_area = 0;
    let mut stack: Vec<usize> = Vec::with_capacity(cols + 1);
    for row in 0..rows {
        for col in 0..cols {
            heights[col] = if cells[row * cols + col] {
                heights[col] + 1
            } else {
                0
            };
        }
        stack.clear();
        for col in 0..=cols {
            while let Some(&top) = stack.last() {
                if heights[top] <= heights[col] {
                    break;
                }
                stack.pop();
                let left = stack.last().map_or(0, |&l| l + 1);
                let area = heights[top] * (col - left);
                if area > best_area {
                    best_area = area;
                    best = Some((left, row + 1 - heights[top], col, row + 1));
                }
            }
            stack.push(col);
        }
    }
    best
}

/// Film base: clear film is the brightest film on a negative, and it is even. So split the
/// scan into small cells, keep the even ones near the brightest level, and read the largest
/// rectangle of them. Holes, film markings and picture detail break a cell's evenness, and
/// the holder and exposed film are darker. Film edges come first, since an even bright patch
/// inside the picture may be a deep shadow; a strip across the scan can be the gap between two
/// frames.
///
/// Light through a sprocket hole is even too, and brighter than film where the scan didn't clip
/// it. Such patches are too small to be a film edge, so when the brightest cells form none,
/// stand clear of the rest by more than film's own density, and have even film of the next
/// level around them, as holes punched in clear film do, the search goes on below them.
///
/// Coarse grain makes clear film uneven pixel by pixel. So when no cell-by-pixel search finds
/// clear film, a second one takes a cell as even when its quarters have the same mean: grain
/// averages out over a quarter, where an edge or a marking doesn't. It comes second, asks for
/// a longer patch and doesn't look below the brightest cells, because it also passes smooth
/// picture and fine texture, which the first leaves out.
///
/// On the coarsest film even the quarters differ. So a third search, when that one finds
/// nothing either, lets them differ by what the cell's own grain explains, measured between
/// neighboring pixels, and takes in the odd cell that still falls outside. Textured picture
/// passes that too, so the patch must be more than one cell thick.
pub fn detect_base(small: &Rgb32) -> BaseReading {
    detect_base_near(small, &near_clipped(small))
}

/// [`detect_base`] with the scan's [`near_clipped`] mask.
fn detect_base_near(small: &Rgb32, near: &[bool]) -> BaseReading {
    let (w, h) = (small.width, small.height);
    let side = (w.max(h) / BASE_CELLS_LONG_SIDE).max(2);
    let (cols, rows) = (w / side, h / side);
    let mut even = vec![false; cols * rows];
    let mut even_quarters = vec![false; cols * rows];
    let mut even_grain = vec![false; cols * rows];
    let mut level = vec![0.0f32; cols * rows];
    let mut values: [Vec<f32>; 3] = std::array::from_fn(|_| Vec::with_capacity(side * side));
    let mut steps: Vec<f32> = Vec::with_capacity(side * side);
    let half = side / 2;
    for row in 0..rows {
        for col in 0..cols {
            let cell = row * cols + col;
            for v in &mut values {
                v.clear();
            }
            // Sums of each channel over the cell's four quarters, and their pixel counts.
            let mut quarters = [[0.0f32; 3]; 4];
            let mut counts = [0usize; 4];
            let mut touches_clipped = false;
            for y in row * side..(row + 1) * side {
                for x in col * side..(col + 1) * side {
                    let at = y * w + x;
                    touches_clipped |= near[at];
                    let quarter = usize::from(y - row * side >= half) * 2
                        + usize::from(x - col * side >= half);
                    counts[quarter] += 1;
                    for (c, v) in values.iter_mut().enumerate() {
                        let value = small.data[at * 3 + c];
                        v.push(value);
                        quarters[quarter][c] += value;
                    }
                }
            }
            if touches_clipped {
                continue;
            }
            let (mut sum, mut flat, mut flat_quarters, mut flat_grain) = (0.0, true, true, true);
            for (c, v) in values.iter_mut().enumerate() {
                // Grain as the noise of one pixel, from the differences between neighbors along
                // each line of the cell: their median leaves out the few across an edge, and
                // for noise it is 0.954 of the standard deviation.
                steps.clear();
                steps.extend(
                    v.chunks_exact(side)
                        .flat_map(|line| line.windows(2).map(|pair| (pair[1] - pair[0]).abs())),
                );
                let mid = median(v).max(1e-4);
                let grain = (median(&mut steps) / 0.954).min(BASE_MAX_GRAIN * mid);
                flat &= percentile(v, 90.0) - percentile(v, 10.0) < BASE_CELL_SPREAD * mid;
                let means = [0, 1, 2, 3].map(|q| quarters[q][c] / counts[q] as f32);
                let (low, high) = means
                    .iter()
                    .fold((f32::MAX, f32::MIN), |(l, h), &m| (l.min(m), h.max(m)));
                // The mean of a quarter's pixels carries its share of the grain.
                let from_grain = BASE_GRAIN_RANGE * grain / ((side * side) as f32 / 4.0).sqrt();
                flat_quarters &= high - low < BASE_CELL_SPREAD * mid;
                flat_grain &= high - low < (BASE_CELL_SPREAD * mid).max(from_grain);
                sum += mid;
            }
            even[cell] = flat;
            even_quarters[cell] = flat_quarters;
            even_grain[cell] = flat_grain;
            level[cell] = sum / 3.0;
        }
    }
    let band_cols = (cols as f32 * BASE_EDGE_BAND).ceil() as usize;
    let band_rows = (rows as f32 * BASE_EDGE_BAND).ceil() as usize;
    let in_band = |i: usize| {
        let (row, col) = (i / cols, i % cols);
        row < band_rows || row + band_rows >= rows || col < band_cols || col + band_cols >= cols
    };
    let long_enough = |(l, t, r, b): (usize, usize, usize, usize), share: f32| {
        (r - l) as f32 >= share * cols as f32 || (b - t) as f32 >= share * rows as f32
    };
    // The largest patch of clear film among `cells`, and whether it's large enough to trust,
    // with the level the cells had to reach.
    let clear_patch = |cells: &[bool], edge_share: f32, bridge: bool| {
        let mut levels: Vec<f32> = (0..cols * rows)
            .filter(|&i| cells[i])
            .map(|i| level[i])
            .collect();
        if levels.is_empty() {
            return None;
        }
        let bright = percentile(&mut levels, BASE_LEVEL_PERCENTILE) * BASE_LEVEL_RANGE;
        let mut clear: Vec<bool> = (0..cols * rows)
            .map(|i| cells[i] && level[i] >= bright)
            .collect();
        if bridge {
            // Grain leaves the odd cell of clear film uneven. One at the level of clear film,
            // between two clear cells, is part of the patch: the reading is a median.
            let even = clear.clone();
            for i in (0..cols * rows).filter(|&i| !even[i] && level[i] >= bright) {
                let (row, col) = (i / cols, i % cols);
                let across = col > 0 && col + 1 < cols && even[i - 1] && even[i + 1];
                let along = row > 0 && row + 1 < rows && even[i - cols] && even[i + cols];
                clear[i] = across || along;
            }
        }
        let at_edge: Vec<bool> = (0..cols * rows).map(|i| clear[i] && in_band(i)).collect();
        // Bridged cells are only as good as their neighbors, so such a patch is two cells
        // thick at least: a single line of them could be a run of picture.
        let thick_enough = |(l, t, r, b): (usize, usize, usize, usize)| {
            !bridge || (r - l).min(b - t) >= BASE_MIN_GRAINY_THICKNESS
        };
        let edge = largest_rect(&at_edge, cols, rows)
            .filter(|&r| long_enough(r, edge_share) && thick_enough(r));
        let patch = match edge {
            Some(rect) => (rect, true),
            None => {
                let rect = largest_rect(&clear, cols, rows)?;
                let trusted = long_enough(rect, BASE_MIN_GAP_SHARE) && thick_enough(rect);
                (rect, trusted)
            }
        };
        Some((patch, bright))
    };
    // Clear film among `cells`, looking below light through holes when the brightest is no film,
    // and whether it was found around such holes.
    let search = |cells: &[bool], edge_share: f32, past_light: bool, bridge: bool| {
        let (patch, bright) = clear_patch(cells, edge_share, bridge)?;
        if patch.1 || !past_light {
            return Some((patch, false));
        }
        // Density is a ratio of levels, so this far below the brightest cells is a level.
        let below = bright * 10f32.powf(-BASE_LIGHT_DENSITY);
        let film: Vec<bool> = (0..cols * rows)
            .map(|i| cells[i] && level[i] < bright)
            .collect();
        let Some((under @ (_, true), next)) = clear_patch(&film, edge_share, bridge) else {
            return Some((patch, false));
        };
        // A hole is punched in clear film, so the even cells around the bright patches are at
        // the level found below them. Around a short patch of clear film they're picture.
        let light: Vec<bool> = (0..cols * rows)
            .map(|i| cells[i] && level[i] >= bright)
            .collect();
        let around = dilate(light.clone(), cols, rows, BASE_LIGHT_REACH);
        let (mut beside, mut clear_beside) = (0, 0);
        for i in (0..cols * rows).filter(|&i| around[i] && !light[i] && film[i]) {
            beside += 1;
            clear_beside += usize::from(level[i] >= next);
        }
        if next < below && clear_beside > 0 && clear_beside * 2 >= beside {
            Some((under, true))
        } else {
            Some((patch, false))
        }
    };
    // Each search is looser than the one before, so it runs only when that one found nothing,
    // and the first patch any of them came up with stands in when none can be trusted.
    let searches = [
        (&even, BASE_MIN_EDGE_SHARE, true, false),
        (&even_quarters, BASE_MIN_GRAINY_EDGE_SHARE, false, false),
        (&even_grain, BASE_MIN_GRAINY_EDGE_SHARE, false, true),
    ];
    let mut guess = None;
    let mut trusted = None;
    for (cells, edge_share, past_light, bridge) in searches {
        // Grain can't be told from detail in quarters of a pixel or two.
        if bridge && side < BASE_MIN_GRAINY_CELL {
            continue;
        }
        match search(cells, edge_share, past_light, bridge) {
            Some(patch @ ((_, true), _)) => {
                trusted = Some(patch);
                break;
            }
            patch => guess = guess.or(patch),
        }
    }
    let Some(((rect, found), around_holes)) = trusted.or(guess) else {
        return BaseReading {
            rgb: channel_medians(small),
            area: NRect::FULL,
            found: false,
            picture: None,
            around_holes: false,
        };
    };
    let pixels = crate::image::Rect {
        left: rect.0 * side,
        top: rect.1 * side,
        right: rect.2 * side,
        bottom: rect.3 * side,
    };
    BaseReading {
        rgb: channel_medians(&small.crop(pixels)),
        area: NRect::from_pixels(pixels, w, h),
        found,
        picture: None,
        around_holes,
    }
}

/// The area a frame is measured on: the one drawn, or the centered share.
fn measured_area(hints: &Hints) -> NRect {
    hints.analysis.unwrap_or_else(|| {
        NRect::centered(hints.area_percent.unwrap_or(DEFAULT_AREA_PERCENT) / 100.0)
    })
}

/// Per channel, the light that the thinnest film in `area` lets through: a high percentile, leaving
/// out the holder, and clipped light through holes with its glare. `None` when too little film is
/// measured.
fn picture_floor(
    small: &Rgb32,
    area: NRect,
    near: &[bool],
    holder: Option<&[bool]>,
) -> Option<[f32; 3]> {
    let w = small.width;
    let r = area.to_pixels(w, small.height);
    let mut light: [Vec<f32>; 3] = Default::default();
    for y in r.top..r.bottom {
        for x in r.left..r.right {
            let at = y * w + x;
            if near[at] || holder.is_some_and(|mask| mask[at]) {
                continue;
            }
            let p = small.get(x, y);
            for (c, v) in light.iter_mut().enumerate() {
                v.push(p[c]);
            }
        }
    }
    if light[0].len() < BASE_FLOOR_MIN_PIXELS {
        return None;
    }
    Some(light.map(|mut v| percentile(&mut v, BASE_FLOOR_PERCENTILE)))
}

/// The film base a frame shows on an image from [`analysis_image`]: [`detect_base`], raised where
/// it is darker than the picture measured with `hints`. A base raised that way wasn't clear film,
/// so it counts as not found.
pub fn read_base(small: &Rgb32, hints: &Hints) -> BaseReading {
    read_base_with_holder(small, hints).0
}

/// [`read_base`], and the holder that measuring with that base leaves out: [`holder_pixels`] for
/// it, or `None` for a drawn area, which is measured as drawn.
fn read_base_with_holder(small: &Rgb32, hints: &Hints) -> (BaseReading, Option<Vec<bool>>) {
    let holder_for = |base_rgb| match hints.analysis {
        Some(_) => None,
        None => holder_pixels(small, base_rgb),
    };
    let near = near_clipped(small);
    let mut detected = detect_base_near(small, &near);
    let holder = holder_for(detected.rgb);
    detected.picture = picture_floor(small, measured_area(hints), &near, holder.as_deref());
    // Clear film found around holes was checked against the film beside them already, and the
    // light through them, brighter than any film, would raise it.
    if detected.found && detected.around_holes {
        return (detected, holder);
    }
    let Some(floor) = detected.picture else {
        return (detected, holder);
    };
    let limit = 10f32.powf(BASE_FLOOR_MARGIN);
    if (0..3).all(|c| floor[c] <= detected.rgb[c] * limit) {
        return (detected, holder);
    }
    let raised = BaseReading {
        rgb: [0, 1, 2].map(|c| detected.rgb[c].max(floor[c])),
        found: false,
        ..detected
    };
    (raised, holder_for(raised.rgb))
}

/// Gains for the channels of a raw file under which its film base is gray, with green's at 1, from
/// a small picture of its mosaic: what a demosaic works best on. They're undone after it, so a
/// base that was misread can cost fine detail but doesn't shift the colors.
pub fn demosaic_gains(small: &Rgb32) -> [f32; 3] {
    let base = read_base(small, &Hints::default()).rgb;
    base.map(|level| (base[1] / level).clamp(1.0 / DEMOSAIC_GAIN_LIMIT, DEMOSAIC_GAIN_LIMIT))
}

/// Estimate film base, image area, density points and balance from a full-res scan.
pub fn estimate(scan: &Rgb32, hints: &Hints) -> Estimate {
    estimate_on(&analysis_image(scan), hints)
}

/// The downsampled copy estimates are computed on; callers may cache it.
pub fn analysis_image(scan: &Rgb32) -> Rgb32 {
    scan.downsample(ANALYSIS_FACTOR)
}

fn in_band(px: &[f32; 3], gray: &[GrayCurve; 2], band: f32) -> bool {
    (px[0] - gray[0].value(px[1])).abs() < band && (px[2] - gray[1].value(px[1])).abs() < band
}

/// Least-squares weights of `N` terms that add up to a value, each pulled toward 0 by `pull`.
/// `rows` holds a bin's terms and its value.
fn fit_pulled<const N: usize>(
    rows: impl Iterator<Item = ([f32; N], f32)>,
    pull: [f32; N],
) -> [f32; N] {
    let w2 = (GRAY_BIN_WEIGHT * GRAY_BIN_WEIGHT) as f64;
    let mut normal = [[0.0f64; N]; N];
    let mut right = [0.0f64; N];
    for i in 0..N {
        normal[i][i] = pull[i] as f64;
    }
    for (terms, value) in rows {
        for i in 0..N {
            for j in 0..N {
                normal[i][j] += w2 * terms[i] as f64 * terms[j] as f64;
            }
            right[i] += w2 * terms[i] as f64 * value as f64;
        }
    }
    // Gauss-Jordan elimination. The pulls keep every pivot above 0.
    for i in 0..N {
        let (pivot, value) = (normal[i], right[i]);
        for r in (0..N).filter(|&r| r != i) {
            let factor = normal[r][i] / pivot[i];
            for (cell, p) in normal[r].iter_mut().zip(pivot) {
                *cell -= factor * p;
            }
            right[r] -= factor * value;
        }
    }
    std::array::from_fn(|i| (right[i] / normal[i][i]) as f32)
}

/// One layer's gray curve through `points` of green density and its own, pulled toward `start`
/// (bend, slope). With `step_range`, the curve may also step beside the base, that far. It rises
/// from the base by [`GRAY_MIN_SLOPE`] at least.
fn fit_curve(points: &[(f32, f32)], start: [f32; 2], step_range: Option<[f32; 2]>) -> GrayCurve {
    let off_start = |g: f32, d: f32| d - (start[0] * g + start[1]) * g;
    let with_step = |step: f32| {
        let rows = points
            .iter()
            .map(|&(g, d)| ([g * g, g], off_start(g, d) - step * step_share(g)));
        let [bend, slope] = fit_pulled(rows, [GRAY_PULL; 2]);
        GrayCurve {
            bend: start[0] + bend,
            slope: start[1] + slope,
            top: 1.0,
            step,
        }
    };
    let plain = with_step(0.0);
    if plain.slope < GRAY_MIN_SLOPE {
        // No film's layers do this, but the near-neutral pixels of an odd frame can. Hold the slope
        // and fit the bend alone.
        let rows = points
            .iter()
            .map(|&(g, d)| ([g * g], off_start(g, d) - (GRAY_MIN_SLOPE - start[1]) * g));
        let [bend] = fit_pulled(rows, [GRAY_PULL]);
        return GrayCurve {
            bend: start[0] + bend,
            slope: GRAY_MIN_SLOPE,
            ..plain
        };
    }
    let Some([low, high]) = step_range else {
        return plain;
    };
    let rows = points
        .iter()
        .map(|&(g, d)| ([g * g, g, step_share(g)], off_start(g, d)));
    let [_, _, step] = fit_pulled(rows, [GRAY_PULL, GRAY_PULL, GRAY_STEP_PULL]);
    let stepped = with_step(step.clamp(low, high));
    // A step up makes the curve steeper at the base only, so past it the slope has to do.
    let rise = |c: &GrayCurve| c.slope + c.step.min(0.0) / GRAY_STEP_DENSITY;
    if rise(&stepped) >= GRAY_MIN_SLOPE {
        return stepped;
    }
    // The fitted slope, and so the rise, is linear in a step one way: take the share of it that
    // leaves the curve just steep enough.
    let share = (plain.slope - GRAY_MIN_SLOPE) / (plain.slope - rise(&stepped));
    with_step(stepped.step * share)
}

/// Gray curves of one frame from density-above-base pixels, without any reference: repeatedly
/// take the pixels near the current curves, and fit the median of each density bin.
fn fit_gray(density: &[[f32; 3]]) -> [GrayCurve; 2] {
    let dense: Vec<[f32; 3]> = density
        .iter()
        .filter(|p| p[1] > GRAY_MIN_DENSITY)
        .copied()
        .collect();
    let mut gray = GRAY_PRIOR.map(|[bend, slope]| GrayCurve {
        bend,
        slope,
        top: 1.0,
        step: 0.0,
    });
    for (round, band) in GRAY_BANDS.into_iter().enumerate() {
        let mut bins = vec![Vec::new(); GRAY_BIN_EDGES.len() - 1];
        for p in dense.iter().filter(|p| in_band(p, &gray, band)) {
            let i = GRAY_BIN_EDGES.partition_point(|&e| e <= p[1]);
            if (1..GRAY_BIN_EDGES.len()).contains(&i) {
                bins[i - 1].push(*p);
            }
        }
        let medians: Vec<[f32; 3]> = bins
            .iter()
            .filter(|b| b.len() >= GRAY_MIN_BIN_PIXELS)
            .map(|b| [0, 1, 2].map(|c| median(&mut b.iter().map(|p| p[c]).collect::<Vec<_>>())))
            .collect();
        if medians.len() < 4 {
            break;
        }
        let points = |c: usize| medians.iter().map(|m| (m[1], m[c])).collect::<Vec<_>>();
        let stepping = round + GRAY_STEP_ROUNDS >= GRAY_BANDS.len();
        let fit = |layer: usize, c: usize| {
            let range = stepping.then_some(GRAY_STEP_RANGES[layer]);
            fit_curve(&points(c), GRAY_PRIOR[layer], range)
        };
        gray = [fit(0, 0), fit(1, 2)];
    }
    let band = GRAY_BANDS[GRAY_BANDS.len() - 1];
    let mut near: Vec<f32> = dense
        .iter()
        .filter(|p| in_band(p, &gray, band))
        .map(|p| p[1])
        .collect();
    let top = if near.len() > 200 {
        percentile(&mut near, 97.0)
    } else if !dense.is_empty() {
        percentile(&mut dense.iter().map(|p| p[1]).collect::<Vec<_>>(), 90.0)
    } else {
        1.0
    };
    gray.map(|g| GrayCurve { top, ..g })
}

/// `E` of a density-above-base pixel: gray curves, then crosstalk.
#[inline]
fn equivalent_density(d: [f32; 3], gray: &[GrayInverse; 2]) -> [f32; 3] {
    let green = d[1];
    let x = gray[0].equivalent(d[0]) - green;
    let y = gray[1].equivalent(d[2]) - green;
    let g = green + CROSSTALK[2][0] * x + CROSSTALK[2][1] * y;
    [
        g + CROSSTALK[0][0] * x + CROSSTALK[0][1] * y,
        g,
        g + CROSSTALK[1][0] * x + CROSSTALK[1][1] * y,
    ]
}

/// Exposure from the highlights and the scene average together: highlights alone misjudge
/// frames with small bright lights, the average alone misjudges low-key frames.
fn fit_anchor(density: &[[f32; 3]], gray: &[GrayCurve; 2]) -> f32 {
    let gray = gray.map(GrayInverse::new);
    anchor_of(
        density
            .iter()
            .map(|&d| (equivalent_density(d, &gray)[1], d[1])),
        ANCHOR_OFFSET_COLOR,
    )
}

/// Light of a color frame's darkest picture, with the anchor's at 1: of a low percentile of E_g,
/// so that a few stray pixels don't set it.
fn fit_black(density: &[[f32; 3]], gray: &[GrayCurve; 2], anchor: f32) -> f32 {
    let gray = gray.map(GrayInverse::new);
    let mut e: Vec<f32> = density
        .iter()
        .filter(|d| d[1] > BARE_FILM_DENSITY)
        .map(|&d| equivalent_density(d, &gray)[1])
        .collect();
    if e.is_empty() {
        return 0.0;
    }
    light(percentile(&mut e, BLACK_PERCENTILE), anchor).min(1.0)
}

/// Light `l` with the black point `black` taken off. From twice `black`, which is the frame's
/// darkest picture while [`BLACK_SHARE`] is a half, it is `l - black`; below, a parabola through
/// 0 that meets that line with the same slope, so light darker than the picture, like bare film,
/// keeps its order and stays above 0.
/// Clipped to 0 instead, it couldn't be lifted: the tone curve keeps stored 0 at black.
#[inline]
fn minus_black(l: f32, black: f32) -> f32 {
    if l >= 2.0 * black {
        l - black
    } else {
        // f(l) = a·l², with f(2b) = b and f'(2b) = 1: a = 1 / 4b.
        l * l / (4.0 * black)
    }
}

/// Scene-linear light of a density `E`, with the anchor's at 1: the toe, then the film gamma.
#[inline]
fn light(level: f32, anchor: f32) -> f32 {
    let toe = TOE_AMOUNT * (-level.max(TOE_FLOOR) / TOE_SCALE).exp();
    10f32.powf((level - toe - anchor) / GAMMA_REF)
}

/// The anchor from each pixel's `E` and its density above base.
fn anchor_of(levels: impl Iterator<Item = (f32, f32)>, offset: f32) -> f32 {
    let mut e = Vec::new();
    // Bare film says nothing about the scene.
    let (mut sum, mut n) = (0.0f64, 0usize);
    for (level, above_base) in levels {
        e.push(level);
        if above_base > BARE_FILM_DENSITY {
            sum += level as f64;
            n += 1;
        }
    }
    let mean = if n > 0 { (sum / n as f64) as f32 } else { 0.0 };
    0.5 * (percentile(&mut e, 99.0) + mean) + offset
}

/// Gray curves of a black and white frame, which has none: every channel is itself.
const SILVER_GRAY: [GrayCurve; 2] = [GrayCurve {
    bend: 0.0,
    slope: 1.0,
    top: 1.0,
    step: 0.0,
}; 2];

/// How much each channel counts in a black and white density: in proportion to the light it
/// gets through the base. Shot noise in density falls as the signal grows, so this weighs each
/// channel by the inverse of its noise variance.
fn silver_weights(base_rgb: [f32; 3]) -> [f32; 3] {
    let base = base_rgb.map(|b| b.max(1e-6));
    let sum: f32 = base.iter().sum();
    base.map(|b| b / sum)
}

/// Silver density of a pixel: its three densities above base, weighted. Dividing by the base
/// has already taken out the base's tint, fog and the scan's white balance.
#[inline]
fn silver_density(d: [f32; 3], weights: [f32; 3]) -> f32 {
    weights[0] * d[0] + weights[1] * d[1] + weights[2] * d[2]
}

fn fit_anchor_silver(density: &[[f32; 3]], base_rgb: [f32; 3]) -> f32 {
    let weights = silver_weights(base_rgb);
    anchor_of(
        density.iter().map(|&d| {
            let silver = silver_density(d, weights);
            (silver, silver)
        }),
        ANCHOR_OFFSET_BW,
    )
}

/// Where a frame's measurements start: its film base, and density above it on the measured area.
struct Measured {
    base_rgb: [f32; 3],
    base_area: NRect,
    /// The base reading, when no base was picked.
    detected_base: Option<BaseReading>,
    area: NRect,
    /// Each measured pixel.
    density: Vec<[f32; 3]>,
    /// Each measured cell of `FILM_CELL` pixels a side, from its mean light. Cells cut by the
    /// holder, clipped light or the area's edge are left out.
    cells: Vec<[f32; 3]>,
}

fn measure(small: &Rgb32, hints: &Hints) -> Measured {
    let (w, h) = (small.width, small.height);

    // The holder for the base in use, when reading the base found it already.
    let (base_rgb, base_area, detected_base, known_holder) = match hints.base {
        Some(area) => (
            channel_medians(&small.crop(area.to_pixels(w, h))),
            area,
            None,
            None,
        ),
        None => {
            let (read, holder) = read_base_with_holder(small, hints);
            match hints.base_rgb {
                Some(rgb) => (rgb, read.area, Some(read), None),
                None => (read.rgb, read.area, Some(read), Some(holder)),
            }
        }
    };
    let area = measured_area(hints);

    // A drawn area is the user's word on where the picture is, so it's measured as drawn.
    let holder = match hints.analysis {
        Some(_) => None,
        None => known_holder.unwrap_or_else(|| holder_pixels(small, base_rgb)),
    };
    let r = area.to_pixels(w, h);
    let row = r.right - r.left;
    // Which pixels of the area are film: not holder, not light through holes.
    let film: Vec<bool> = (r.top..r.bottom)
        .flat_map(|y| (r.left..r.right).map(move |x| (x, y)))
        .map(|(x, y)| {
            let p = small.get(x, y);
            let held = holder.as_ref().is_some_and(|mask| mask[y * w + x]);
            !held && p[0].max(p[1]).max(p[2]) < CLIPPED
        })
        .collect();
    let is_film = |x: usize, y: usize| film[(y - r.top) * row + (x - r.left)];
    let above_base = |p: [f32; 3]| [0, 1, 2].map(|c| density_above_base(p[c], base_rgb[c]));
    let density = (r.top..r.bottom)
        .flat_map(|y| (r.left..r.right).map(move |x| (x, y)))
        .filter(|&(x, y)| is_film(x, y))
        .map(|(x, y)| above_base(small.get(x, y)))
        .collect();
    let mut cells = Vec::new();
    for top in (r.top..r.bottom.saturating_sub(FILM_CELL - 1)).step_by(FILM_CELL) {
        'cell: for left in (r.left..r.right.saturating_sub(FILM_CELL - 1)).step_by(FILM_CELL) {
            let mut sum = [0.0f32; 3];
            for y in top..top + FILM_CELL {
                for x in left..left + FILM_CELL {
                    if !is_film(x, y) {
                        continue 'cell;
                    }
                    let p = small.get(x, y);
                    for c in 0..3 {
                        sum[c] += p[c];
                    }
                }
            }
            let n = (FILM_CELL * FILM_CELL) as f32;
            cells.push(above_base(sum.map(|v| v / n)));
        }
    }
    Measured {
        base_rgb,
        base_area,
        detected_base,
        area,
        density,
        cells,
    }
}

/// How far a frame strays from black and white, from cells of density above base: how far they
/// lie from the frame's own gray curve (90th percentile, in density), and the slope of red
/// against green density along that curve. The curve runs straight between the median cells of
/// each density bin. `None` when the frame spans too little density to tell.
fn film_reading(cells: &[[f32; 3]]) -> Option<(f32, f32)> {
    let mut bins = vec![Vec::new(); FILM_BIN_COUNT];
    for cell in cells {
        let bin = ((cell[1] - FILM_MIN_DENSITY) / FILM_BIN_WIDTH).floor();
        if bin >= 0.0 && (bin as usize) < FILM_BIN_COUNT {
            bins[bin as usize].push(*cell);
        }
    }
    let knots: Vec<[f32; 3]> = bins
        .iter()
        .filter(|b| b.len() >= FILM_MIN_BIN_CELLS)
        .map(|b| [0, 1, 2].map(|c| median(&mut b.iter().map(|p| p[c]).collect::<Vec<_>>())))
        .collect();
    if knots.len() < FILM_MIN_BINS {
        return None;
    }
    // Least squares through the base: red = slope · green.
    let (rg, gg) = knots.iter().fold((0.0, 0.0), |(rg, gg), k| {
        (rg + k[0] * k[1], gg + k[1] * k[1])
    });
    let on_curve = |g: f32| {
        let i = knots
            .partition_point(|k| k[1] < g)
            .clamp(1, knots.len() - 1);
        let (a, b) = (knots[i - 1], knots[i]);
        let t = (g - a[1]) / (b[1] - a[1]).max(1e-6);
        [a[0] + (b[0] - a[0]) * t, a[2] + (b[2] - a[2]) * t]
    };
    let (lowest, highest) = (knots[0][1], knots[knots.len() - 1][1]);
    let mut off: Vec<f32> = cells
        .iter()
        .filter(|c| (lowest..=highest).contains(&c[1]))
        .map(|c| {
            let [red, blue] = on_curve(c[1]);
            (c[0] - red).hypot(c[2] - blue)
        })
        .collect();
    Some((percentile(&mut off, 90.0), rg / gg))
}

/// Film type from measured cells. Density above base makes it independent of the scan's white
/// balance. A color negative strays from its gray curve wherever the scene has color, and its
/// dye layers rise at different rates even where it hasn't; black and white does neither. A frame
/// that can't tell is color, the conversion that loses nothing.
fn film_of(cells: &[[f32; 3]]) -> Film {
    match film_reading(cells) {
        Some((spread, red_slope))
            if spread < FILM_BW_SPREAD && (red_slope - 1.0).abs() < FILM_BW_RED_SLOPE =>
        {
            Film::Bw
        }
        _ => Film::Color,
    }
}

/// What a frame reads as, whatever its settings choose.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameReading {
    /// The detected film type.
    pub film: Film,
    /// Whether the scan shows clear film for the base.
    pub base_found: bool,
}

impl Measured {
    fn reading(&self, small: &Rgb32, hints: &Hints) -> FrameReading {
        FrameReading {
            film: film_of(&self.cells),
            base_found: self
                .detected_base
                .map_or_else(|| read_base(small, hints).found, |b| b.found),
        }
    }
}

/// What a frame on an image from [`analysis_image`] reads as, without fitting an estimate.
pub fn read_frame(small: &Rgb32, hints: &Hints) -> FrameReading {
    measure(small, hints).reading(small, hints)
}

/// [`estimate_on`], with what the frame reads as, in one pass. `keep` is the film type to convert
/// as when `hints` doesn't choose one: a frame measured again keeps its type, so changing an area
/// or the angle can't switch its conversion. `None` takes the detected type, as a frame's first
/// measurement does.
pub fn measure_frame(small: &Rgb32, hints: &Hints, keep: Option<Film>) -> (Estimate, FrameReading) {
    let m = measure(small, hints);
    let reading = m.reading(small, hints);
    let film = hints.film.or(keep).unwrap_or(reading.film);
    let (gray, anchor, black) = match film {
        Film::Color => {
            let gray = fit_gray(&m.density);
            let anchor = fit_anchor(&m.density, &gray);
            (gray, anchor, fit_black(&m.density, &gray, anchor))
        }
        Film::Bw => (SILVER_GRAY, fit_anchor_silver(&m.density, m.base_rgb), 0.0),
    };
    let estimate = Estimate {
        film,
        base_rgb: m.base_rgb,
        base_area: m.base_area,
        area: m.area,
        gray,
        anchor,
        black,
    };
    (estimate, reading)
}

/// [`estimate`] on an image from [`analysis_image`], detecting the film type unless `hints`
/// chooses it.
pub fn estimate_on(small: &Rgb32, hints: &Hints) -> Estimate {
    measure_frame(small, hints, None).0
}

/// How the camera exposed a scan, as its raw file records it: 0 where it doesn't.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Capture {
    pub shutter_s: f32,
    pub iso: f32,
    pub f_number: f32,
}

/// When a scan was taken, on the camera's clock. Cameras record no time zone with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Taken {
    pub year: u16,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
}

/// What a scan's raw file records about the shot, beyond its pixels, for the positive to
/// carry: a number is 0, and the time `None`, where the file has none.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Shot {
    pub capture: Capture,
    pub focal_length_mm: f32,
    pub taken: Option<Taken>,
}

/// Each frame's capture exposure, relative to the others: shutter time × ISO / f-number². A raw
/// value is the light through the film times this, so one film base under one light reads in
/// proportion to it. Aperture counts only when every frame records one, as manual lenses record
/// none; all frames get 1 when any lacks shutter time or ISO.
pub fn capture_gains(captures: &[Capture]) -> Vec<f32> {
    if captures.iter().any(|c| c.shutter_s <= 0.0 || c.iso <= 0.0) {
        return vec![1.0; captures.len()];
    }
    let apertures = captures.iter().all(|c| c.f_number > 0.0);
    captures
        .iter()
        .map(|c| {
            let aperture = if apertures {
                c.f_number * c.f_number
            } else {
                1.0
            };
            c.shutter_s * c.iso / aperture
        })
        .collect()
}

/// What one frame says about its roll's film base.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct FrameBase {
    /// The frame's own film base, as [`BaseReading::rgb`] or picked by hand.
    pub base_rgb: [f32; 3],
    /// Read on clear film, or picked by hand: not a guess.
    pub found: bool,
    /// [`BaseReading::picture`].
    pub picture: Option<[f32; 3]>,
    pub capture: Capture,
}

/// The median of bases, per channel: it outvotes a frame whose base was misread.
fn roll_base(frame_bases: &[[f32; 3]]) -> [f32; 3] {
    [0, 1, 2].map(|c| median(&mut frame_bases.iter().map(|b| b[c]).collect::<Vec<_>>()))
}

/// The roll's film base for each of its frames, from the frames in `voters`: stock and
/// processing don't change from frame to frame, but the camera's exposure may, so the median is
/// taken with [`capture_gains`] divided out and each frame gets it multiplied back. When no voter
/// shows clear film, as from a holder cut to the frame, the thinnest film across them sets a
/// floor under it: across a roll, some frame's film is likely close to the base. Gray curves
/// stay per frame, which matched finished scans better than curves pooled over a roll. `None`
/// when no frame votes.
pub fn roll_bases(frames: &[FrameBase], voters: &[bool]) -> Option<Vec<[f32; 3]>> {
    let captures: Vec<_> = frames.iter().map(|f| f.capture).collect();
    let gains = capture_gains(&captures);
    let counted: Vec<usize> = (0..frames.len())
        .filter(|&i| voters.get(i) == Some(&true))
        .collect();
    let per_gain = |i: usize, rgb: [f32; 3]| rgb.map(|v| v / gains[i]);
    let bases: Vec<_> = counted
        .iter()
        .map(|&i| per_gain(i, frames[i].base_rgb))
        .collect();
    if bases.is_empty() {
        return None;
    }
    let mut base = roll_base(&bases);
    if !counted.iter().any(|&i| frames[i].found) {
        for &i in &counted {
            if let Some(picture) = frames[i].picture {
                let picture = per_gain(i, picture);
                base = [0, 1, 2].map(|c| base[c].max(picture[c]));
            }
        }
    }
    Some(gains.iter().map(|g| base.map(|v| v * g)).collect())
}

/// The largest signed channel difference from the exposure-adjusted match, if
/// outside the tolerance. A positive fraction means the frame reads higher.
pub fn roll_difference(frame_base: [f32; 3], roll: [f32; 3]) -> Option<(usize, f32)> {
    (0..3)
        .map(|c| (c, frame_base[c] / roll[c].max(1e-6) - 1.0))
        .filter(|(_, delta)| delta.abs() > ROLL_BASE_TOLERANCE)
        .max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
}

pub fn differs_from_roll(frame_base: [f32; 3], roll: [f32; 3]) -> bool {
    roll_difference(frame_base, roll).is_some()
}

/// [`positive_with`] for one pixel on its own. Working out a frame's constants costs far more than a
/// pixel, so only tests do this.
#[cfg(test)]
fn positive(rgb: [f32; 3], e: &Estimate, a: &Adjust) -> [f32; 3] {
    positive_with(rgb, e, &FrameConstants::new(e, a))
}

/// Per-channel gains in stops from the sliders, as a film type takes them: black and white takes
/// exposure only.
fn gains_ev(film: Film, a: &Adjust) -> [f32; 3] {
    match film {
        Film::Color => a.gains_ev(),
        Film::Bw => [a.exposure_ev(); 3],
    }
}

/// What converting a pixel needs that is the same for the whole frame.
struct FrameConstants {
    gains_ev: [f32; 3],
    silver_weights: [f32; 3],
    gray: [GrayInverse; 2],
}

impl FrameConstants {
    fn new(e: &Estimate, a: &Adjust) -> Self {
        FrameConstants {
            gains_ev: gains_ev(e.film, a),
            silver_weights: silver_weights(e.base_rgb),
            gray: e.gray.map(GrayInverse::new),
        }
    }
}

/// Scene-linear positive for one pixel of linear camera RGB, before saturation. Black and white
/// comes out the same in all three channels, with only exposure applied.
#[inline]
fn positive_with(rgb: [f32; 3], e: &Estimate, frame: &FrameConstants) -> [f32; 3] {
    let d = [0, 1, 2].map(|c| density_above_base(rgb[c], e.base_rgb[c]));
    // The black point comes off before the sliders' gains, so they keep black where it is. The
    // anchor's light stays at 1.
    let black = BLACK_SHARE * e.black;
    let linear = |level: f32, gain_ev: f32| {
        minus_black(light(level, e.anchor), black) / (1.0 - black) * 2f32.powf(gain_ev)
    };
    match e.film {
        Film::Color => {
            let eq = equivalent_density(d, &frame.gray);
            [0, 1, 2].map(|c| linear(eq[c], frame.gains_ev[c]))
        }
        Film::Bw => [linear(silver_density(d, frame.silver_weights), frame.gains_ev[1]); 3],
    }
}

/// Linear saturation around Rec.2020 luminance; negative results are clipped to 0.
#[inline]
pub fn saturate(p: [f32; 3], gain: f32) -> [f32; 3] {
    let y = p[0] * REC2020_LUMA[0] + p[1] * REC2020_LUMA[1] + p[2] * REC2020_LUMA[2];
    p.map(|v| (y + gain * (v - y)).max(0.0))
}

/// The positive to judge clipping on: the crop or measured area, with any detected holder turned
/// to clear film. The holder no longer sets the exposure, so it would count as clipped picture.
pub fn picture_for_clipping(scan: &Rgb32, s: &Settings) -> Rgb32 {
    let mut straight = scan.straighten(s.adjust.straighten);
    if s.hints.analysis.is_none() {
        if let Some(holder) = holder_pixels(&straight, s.estimate.base_rgb) {
            let (pixels, _) = straight.data.as_chunks_mut::<3>();
            for (pixel, &is_holder) in pixels.iter_mut().zip(&holder) {
                if is_holder {
                    *pixel = s.estimate.base_rgb;
                }
            }
        }
    }
    let mut level = s.clone();
    level.adjust.straighten = 0.0;
    convert_with(
        &straight,
        &level,
        Some(s.adjust.crop.unwrap_or(s.estimate.area)),
    )
}

/// The positive as it will be written: straighten, crop, invert, saturate, mirror, rotate.
/// `crop_override` replaces the output crop (e.g. `Some(NRect::FULL)` for a full view).
pub fn convert_with(scan: &Rgb32, s: &Settings, crop_override: Option<NRect>) -> Rgb32 {
    convert_straight(scan.straighten(s.adjust.straighten), s, crop_override)
}

/// [`convert`] for a scan that isn't needed afterwards. It converts in the scan's own memory, so
/// a full scan is held once where [`convert`] holds it and its positive. Straightening and a
/// quarter turn still need a second image while they run. The result is the same.
pub fn convert_owned(scan: Rgb32, s: &Settings) -> Rgb32 {
    convert_straight(scan.into_straightened(s.adjust.straighten), s, None)
}

fn convert_straight(straight: Rgb32, s: &Settings, crop_override: Option<NRect>) -> Rgb32 {
    finished(cropped(straight, s, crop_override), s, false)
}

/// A straightened scan cut to its settings' crop.
fn cropped(straight: Rgb32, s: &Settings, crop_override: Option<NRect>) -> Rgb32 {
    let crop = crop_override.or(s.adjust.crop).unwrap_or(NRect::FULL);
    let pixels = crop.to_pixels(straight.width, straight.height);
    straight.into_cropped(pixels)
}

/// How bright clear film shows in the negative view, of display white, which leaves light
/// through holes room above it.
const NEGATIVE_BASE_LEVEL: f32 = 0.8;
/// The color clear color negative film shows in, as linear display RGB: its orange mask, from
/// typical base densities of about 0.4 more in green and 0.65 more in blue than in red.
const NEGATIVE_MASK_RGB: [f32; 3] = [1.0, 0.4, 0.22];

/// A straightened and cropped piece of scan as its settings show it: each pixel converted to
/// the positive, or kept as the negative for looking at, then mirrored and rotated.
fn finished(mut img: Rgb32, s: &Settings, negative: bool) -> Rgb32 {
    let a = &s.adjust;
    if negative {
        let tint = match s.estimate.film {
            Film::Color => NEGATIVE_MASK_RGB,
            Film::Bw => [1.0; 3],
        };
        let base = s.estimate.base_rgb;
        let scale = [0, 1, 2].map(|c| NEGATIVE_BASE_LEVEL * tint[c] / base[c].max(1e-4));
        for_each_part(&mut img.data, 3, |_, part| {
            for px in part.as_chunks_mut::<3>().0 {
                *px = [0, 1, 2].map(|c| px[c] * scale[c]);
            }
        });
    } else {
        let gain = a.saturation_gain();
        let frame = FrameConstants::new(&s.estimate, a);
        for_each_part(&mut img.data, 3, |_, part| {
            for px in part.as_chunks_mut::<3>().0 {
                *px = saturate(positive_with(*px, &s.estimate, &frame), gain);
            }
        });
    }
    if a.flip_h {
        img.flip_h_in_place();
    }
    img.into_rotated_cw(a.rotate)
}

/// The negative itself, framed as [`convert_with`] frames the positive, for looking at the scan:
/// linear display RGB with white at 1. The scan's channels are in the camera's own balance under
/// the scanning light, so each is taken relative to the film base, which then shows as on a light
/// table: neutral for black and white film, and in the orange of its mask for color film. That
/// color stands for the mask and isn't measured.
pub fn negative_with(scan: &Rgb32, s: &Settings, crop_override: Option<NRect>) -> Rgb32 {
    let straight = scan.straighten(s.adjust.straighten);
    finished(cropped(straight, s, crop_override), s, true)
}

/// A rectangle on the picture as shown, mirrored and rotated, back on the cropped scan.
fn unframed(part: NRect, a: &Adjust) -> NRect {
    let back = |u: f32, v: f32| {
        let (x, y) = match a.rotate % 4 {
            1 => (v, 1.0 - u),
            2 => (1.0 - u, 1.0 - v),
            3 => (1.0 - v, u),
            _ => (u, v),
        };
        (if a.flip_h { 1.0 - x } else { x }, y)
    };
    let (p, q) = (back(part.x0, part.y0), back(part.x1, part.y1));
    NRect {
        x0: p.0.min(q.0),
        y0: p.1.min(q.1),
        x1: p.0.max(q.0),
        y1: p.1.max(q.1),
    }
}

/// A part of what a preview shows, from the full scan, for looking at closely: `part` is a
/// rectangle on the picture as shown. A preview is [`convert_with`] or [`negative_with`] on the
/// scan's [`analysis_image`], so the part is framed as that frames it, by its pixels, and lies
/// exactly over it. The scan's own pixels are kept while the part's long side stays within
/// `long_side` pixels, and averaged by the smallest whole factor that fits it otherwise. Only
/// the part is straightened and converted.
pub fn part_with(
    scan: &Scan16,
    s: &Settings,
    crop_override: Option<NRect>,
    part: NRect,
    long_side: usize,
    negative: bool,
) -> Rgb32 {
    let crop = crop_override.or(s.adjust.crop).unwrap_or(NRect::FULL);
    // The preview's crop, in its own pixels, on the scan.
    let (preview_w, preview_h) = (
        (scan.width / ANALYSIS_FACTOR).max(1),
        (scan.height / ANALYSIS_FACTOR).max(1),
    );
    let frame = crop.to_pixels(preview_w, preview_h);
    let (left, top) = (frame.left * ANALYSIS_FACTOR, frame.top * ANALYSIS_FACTOR);
    let (w, h) = (
        ((frame.right - frame.left) * ANALYSIS_FACTOR).min(scan.width - left.min(scan.width)),
        ((frame.bottom - frame.top) * ANALYSIS_FACTOR).min(scan.height - top.min(scan.height)),
    );
    let within = unframed(part, &s.adjust).to_pixels(w.max(1), h.max(1));
    let pixels = crate::image::Rect {
        left: left + within.left,
        right: left + within.right,
        top: top + within.top,
        bottom: top + within.bottom,
    };
    let long = (pixels.right - pixels.left).max(pixels.bottom - pixels.top);
    let factor = long.div_ceil(long_side.max(1)).max(1);
    let img = scan.straightened_part(s.adjust.straighten, pixels, factor);
    finished(img, s, negative)
}

pub fn convert(scan: &Rgb32, s: &Settings) -> Rgb32 {
    convert_with(scan, s, None)
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: [f32; 3] = [0.3, 0.4, 0.25];
    const CURVES: [GrayCurve; 2] = [
        GrayCurve {
            bend: -0.15,
            slope: 0.9,
            top: 1.2,
            step: 0.0,
        },
        GrayCurve {
            bend: 0.25,
            slope: 0.85,
            top: 1.2,
            step: 0.0,
        },
    ];

    /// A film whose red starts late and whose blue starts early beside the base.
    const STEPPED: [GrayCurve; 2] = [
        GrayCurve {
            step: -0.03,
            ..CURVES[0]
        },
        GrayCurve {
            step: 0.03,
            ..CURVES[1]
        },
    ];

    const LOG10_2: f32 = std::f32::consts::LOG10_2;

    fn est() -> Estimate {
        Estimate {
            film: Film::Color,
            base_rgb: BASE,
            base_area: NRect::FULL,
            area: NRect::FULL,
            gray: CURVES,
            anchor: 0.7,
            black: 0.0,
        }
    }

    #[test]
    fn copied_adjustments_bring_tone_and_color_and_leave_the_frame_its_geometry() {
        let crop = NRect {
            x0: 0.1,
            y0: 0.1,
            x1: 0.9,
            y1: 0.8,
        };
        let from = Adjust {
            exposure: 10.0,
            contrast: 20.0,
            blacks: -5.0,
            shadows: 6.0,
            highlights: -7.0,
            whites: 8.0,
            look: Look::Hard,
            temperature: 15.0,
            tint: -4.0,
            saturation: 30.0,
            straighten: 1.5,
            crop: Some(crop),
            flip_h: true,
            rotate: 3,
        };
        let own = Adjust {
            exposure: -50.0,
            temperature: -9.0,
            straighten: -0.4,
            rotate: 1,
            ..Adjust::default()
        };
        // Tone and color come over, and the frame keeps how it's turned and cropped.
        let both = own.with_develop_of(&from, true);
        let expected = Adjust {
            straighten: -0.4,
            crop: None,
            flip_h: false,
            rotate: 1,
            ..from.clone()
        };
        assert_eq!(both, expected);
        // Without color, the frame keeps its own.
        let tone = own.with_develop_of(&from, false);
        let expected = Adjust {
            temperature: -9.0,
            tint: 0.0,
            saturation: 0.0,
            ..expected
        };
        assert_eq!(tone, expected);
        // Copying a frame's adjustments onto itself changes nothing.
        assert_eq!(from.with_develop_of(&from, true), from);
    }

    #[test]
    fn converting_in_the_scans_own_memory_gives_the_same_positive() {
        let scan = scan_in_holder(false);
        let part = NRect {
            x0: 0.1,
            y0: 0.2,
            x1: 0.8,
            y1: 0.9,
        };
        let cases = [
            (0, false, 0.0, None),
            (1, true, 0.0, None),
            (2, false, 1.5, Some(part)),
            (3, true, 0.0, Some(part)),
        ];
        for (rotate, flip_h, straighten, crop) in cases {
            let adjust = Adjust {
                rotate,
                flip_h,
                straighten,
                crop,
                ..Adjust::default()
            };
            let s = Settings::new(est(), adjust);
            // The conversion as it was before it worked in place: a copy for each step.
            let a = &s.adjust;
            let straight = scan.straighten(a.straighten);
            let pixels = a.crop.unwrap_or(NRect::FULL);
            let mut copied = straight.crop(pixels.to_pixels(straight.width, straight.height));
            let frame = FrameConstants::new(&s.estimate, a);
            for px in copied.data.as_chunks_mut::<3>().0 {
                *px = saturate(positive_with(*px, &s.estimate, &frame), a.saturation_gain());
            }
            if a.flip_h {
                copied = copied.flip_h();
            }
            let copied = copied.rotate_cw(a.rotate);
            for converted in [convert(&scan, &s), convert_owned(scan.clone(), &s)] {
                assert_eq!(
                    (converted.width, converted.height),
                    (copied.width, copied.height)
                );
                assert_eq!(converted.data, copied.data);
            }
        }
    }

    /// Film with varied neutral density in the middle of a scan, and holder on the sides.
    fn scan_in_holder(holder: bool) -> Rgb32 {
        let mut scan = Rgb32::new(400, 300);
        for y in 0..300 {
            for x in 0..400 {
                let side = !(80..320).contains(&x);
                let d = if holder && side {
                    2.2
                } else {
                    0.2 + 0.9 * (((x * 7 + y * 13) % 97) as f32 / 96.0)
                };
                let px = pixel([d, d, d]);
                scan.data[(y * 400 + x) * 3..(y * 400 + x) * 3 + 3].copy_from_slice(&px);
            }
        }
        scan
    }

    fn with_base() -> Hints {
        Hints {
            base_rgb: Some(BASE),
            ..Hints::default()
        }
    }

    #[test]
    fn a_holder_doesnt_set_the_exposure_and_a_drawn_area_overrides_it() {
        let scan = scan_in_holder(true);
        let mask = holder_pixels(&scan, BASE).unwrap();
        assert!(mask[150 * 400 + 5] && mask[150 * 400 + 395], "holder");
        assert!(!mask[150 * 400 + 200], "picture");

        // Measured around the holder, as if only the film were in the scan.
        let film = NRect::from_pixels(
            crate::image::Rect {
                left: 90,
                top: 23,
                right: 310,
                bottom: 277,
            },
            400,
            300,
        );
        let drawn = |analysis| Hints {
            analysis: Some(analysis),
            ..with_base()
        };
        let ignored = estimate_on(&scan, &with_base()).anchor;
        assert!((ignored - estimate_on(&scan, &drawn(film)).anchor).abs() < 0.02);

        // A drawn area is measured as drawn, holder included.
        assert!(estimate_on(&scan, &drawn(NRect::FULL)).anchor > ignored + 0.3);
    }

    #[test]
    fn a_scan_without_a_holder_measures_as_before() {
        let scan = scan_in_holder(false);
        assert_eq!(holder_pixels(&scan, BASE), None);
        assert_eq!(holder_areas(&scan, BASE), Vec::new());
    }

    #[test]
    fn dense_picture_is_not_a_holder() {
        // Inside the frame, away from the edge.
        let mut scan = scan_in_holder(false);
        for y in 100..200 {
            for x in 150..250 {
                let px = pixel([2.2, 2.2, 2.2]);
                scan.data[(y * 400 + x) * 3..(y * 400 + x) * 3 + 3].copy_from_slice(&px);
            }
        }
        assert_eq!(holder_pixels(&scan, BASE), None);
        // Touching the edge and running into the center: picture on a scan with no holder.
        for y in 140..160 {
            for x in 0..250 {
                let px = pixel([2.2, 2.2, 2.2]);
                scan.data[(y * 400 + x) * 3..(y * 400 + x) * 3 + 3].copy_from_slice(&px);
            }
        }
        assert_eq!(holder_pixels(&scan, BASE), None);
    }

    #[test]
    fn holder_areas_cover_exactly_the_holder_pixels() {
        let scan = scan_in_holder(true);
        let mask = holder_pixels(&scan, BASE).unwrap();
        let areas = holder_areas(&scan, BASE);
        assert!(!areas.is_empty() && areas.len() < 20);
        let mut drawn = vec![false; mask.len()];
        for area in areas {
            let r = area.to_pixels(400, 300);
            for y in r.top..r.bottom {
                drawn[y * 400 + r.left..y * 400 + r.right].fill(true);
            }
        }
        assert!(drawn == mask);
    }

    #[test]
    fn a_picked_base_wins_over_a_roll_base() {
        let base = [0.3, 0.4, 0.25];
        let mut scan = Rgb32::new(64, 48);
        for (i, v) in scan.data.iter_mut().enumerate() {
            *v = 0.05 + (i % 89) as f32 / 100.0;
        }
        let mut hints = Hints {
            base_rgb: Some(base),
            ..Hints::default()
        };
        assert_eq!(estimate_on(&scan, &hints).base_rgb, base);
        hints.base = Some(NRect::FULL);
        assert_ne!(estimate_on(&scan, &hints).base_rgb, base);
    }

    #[test]
    fn a_detected_holder_isnt_judged_as_clipped_picture() {
        let scan = scan_in_holder(true);
        let hints = with_base();
        let mut s = Settings::new(estimate_on(&scan, &hints), Adjust::default());
        s.hints = hints;
        let brightest = |img: &Rgb32| img.data.iter().cloned().fold(0.0f32, f32::max);
        let holder_kept = convert_with(&scan, &s, Some(s.estimate.area));
        let judged = picture_for_clipping(&scan, &s);
        assert!(brightest(&judged) < brightest(&holder_kept));

        // A drawn area is measured as drawn, and judged as drawn.
        s.hints.analysis = Some(s.estimate.area);
        assert_eq!(picture_for_clipping(&scan, &s).data, holder_kept.data);
    }

    #[test]
    fn a_drawn_base_reads_the_straightened_scan_it_was_drawn_on() {
        let (side, off_center, degrees) = (400usize, 150.0f32, 10.0f32);
        let center = (side as f32 - 1.0) / 2.0;
        let mut scan = Rgb32::new(side, side);
        scan.data.fill(0.2);
        for y in 190..210 {
            for x in 340..360 {
                scan.data[(y * side + x) * 3..(y * side + x + 1) * 3].fill(0.8);
            }
        }
        // Where straightening moves the patch: its offset, turned by the angle.
        let (s, c) = degrees.to_radians().sin_cos();
        let (x, y) = (
            (center + c * off_center) / side as f32,
            (center + s * off_center) / side as f32,
        );
        let hints = Hints {
            base: Some(NRect {
                x0: x - 0.01,
                y0: y - 0.01,
                x1: x + 0.01,
                y1: y + 0.01,
            }),
            ..Hints::default()
        };
        assert!((estimate_on(&scan.straighten(degrees), &hints).base_rgb[1] - 0.8).abs() < 0.01);
        assert!((estimate_on(&scan, &hints).base_rgb[1] - 0.2).abs() < 0.01);
    }

    fn pixel(d: [f32; 3]) -> [f32; 3] {
        [0, 1, 2].map(|c| BASE[c] * 10f32.powf(-d[c]))
    }

    /// A neutral of green density `g` on the given curves.
    fn neutral(g: f32, gray: &[GrayCurve; 2]) -> [f32; 3] {
        [gray[0].value(g), g, gray[1].value(g)]
    }

    #[test]
    fn gray_curve_inverts_and_continues_past_its_ends() {
        // The last one rises from the base as little as a fit allows.
        let flattest = GrayCurve {
            slope: 1.0,
            step: -0.04,
            ..CURVES[0]
        };
        for curve in CURVES.into_iter().chain(STEPPED).chain([flattest]) {
            let end = curve.value(curve.top);
            for i in 1..=20 {
                let g = curve.top * i as f32 / 20.0;
                assert!((curve.equivalent(curve.value(g)) - g).abs() < 1e-4, "{g}");
            }
            let samples: Vec<f32> = (-20..=80)
                .map(|i| curve.equivalent(i as f32 * 0.03))
                .collect();
            assert!(samples.windows(2).all(|w| w[1] > w[0]));
            assert!(curve.equivalent(end + 0.5) > curve.top);
            assert!(curve.equivalent(-0.1) < 0.0);
            // No jump at the base, where the deepest shadows are.
            assert!(curve.equivalent(0.0).abs() < 1e-4);
            assert!(curve.equivalent(1e-4).abs() < 1e-3);
        }
        let straight = GrayCurve {
            bend: 0.0,
            slope: 0.8,
            top: 1.0,
            step: 0.0,
        };
        assert!((straight.equivalent(0.4) - 0.5).abs() < 1e-5);
    }

    #[test]
    fn the_table_for_whole_images_gives_what_the_curve_does() {
        // The last one rises from the base as little as a fit allows, so it's the most curved.
        let flattest = GrayCurve {
            slope: 1.0,
            step: -0.04,
            ..CURVES[0]
        };
        for curve in CURVES.into_iter().chain(STEPPED).chain([flattest]) {
            let inverse = GrayInverse::new(curve);
            for i in -2000..20000 {
                let d = i as f32 * 0.0001;
                let (got, want) = (inverse.equivalent(d), curve.equivalent(d));
                assert!((got - want).abs() < 1e-4, "{got} for {want} at {d}");
            }
        }
    }

    #[test]
    fn a_curve_with_a_step_never_turns_back_where_its_parts_meet() {
        let curve = |bend, slope, top, step| GrayCurve {
            bend,
            slope,
            top,
            step,
        };
        let curves = [
            curve(0.0, 1.0, 1.0, 0.04),
            curve(0.0, 1.0, 1.0, -0.04),
            // They end where the step does, and before it.
            curve(0.0, 1.0, 0.4, -0.04),
            curve(0.1, 1.0, 0.25, 0.04),
            // Rises only by its step, so the last of it is nearly flat.
            curve(0.0, 0.001, 0.25, 0.04),
        ];
        for curve in curves.into_iter().chain(STEPPED) {
            let inverse = GrayInverse::new(curve);
            for join in [0.0, curve.value(curve.top.min(0.4)), curve.value(curve.top)] {
                let around: Vec<f32> = (-50..=50).map(|i| join + i as f32 * 1e-6).collect();
                for pair in around.windows(2) {
                    // As close as single precision gets on a nearly flat curve.
                    let noise = 1e-6 + 2e-7 / curve.slope;
                    let (a, b) = (curve.equivalent(pair[0]), curve.equivalent(pair[1]));
                    assert!(b >= a - noise, "{curve:?}: {a} then {b} at {}", pair[0]);
                    let (a, b) = (inverse.equivalent(pair[0]), inverse.equivalent(pair[1]));
                    assert!(b >= a - noise, "{curve:?}: {a} then {b} at {}", pair[0]);
                }
            }
            let end = curve.equivalent(curve.value(curve.top));
            assert!((end - curve.top).abs() < 1e-3, "{end} for {}", curve.top);
        }
    }

    #[test]
    fn a_saved_curve_that_makes_no_sense_still_converts() {
        // Edited by hand: falling from the base on, flat, or ending at or below it.
        for (bend, slope, top, step) in [
            (-0.15, -0.1, 1.2, 0.03),
            (-0.15, -0.1, 1.2, -0.03),
            (0.2, -0.5, 1.0, -0.04),
            (0.0, 0.0, 1.0, 0.04),
            (0.1, 0.9, 0.0, 0.04),
            (0.1, 0.9, -1.0, -0.04),
            (1e30, -1e30, 1e30, 1e30),
        ] {
            let inverse = GrayInverse::new(GrayCurve {
                bend,
                slope,
                top,
                step,
            });
            for d in [-0.5, 0.0, 1e-6, 0.01, 0.1, 0.5, 2.0] {
                assert!(!inverse.equivalent(d).is_nan(), "{bend} {slope} at {d}");
            }
        }
    }

    #[test]
    fn a_fit_rises_from_the_base_whatever_the_pixels() {
        // Pixels that fall away from the base, as no film's layers do, and rise steeply later.
        for sign in [1.0, -1.0] {
            let points: Vec<_> = (0..12)
                .map(|i| 0.17 + 0.09 * i as f32)
                .map(|g| (g, (0.8 * g - 0.1) * g + sign * 0.03 * step_share(g)))
                .collect();
            for (layer, start) in GRAY_PRIOR.into_iter().enumerate() {
                for range in [None, Some(GRAY_STEP_RANGES[layer])] {
                    let curve = fit_curve(&points, start, range);
                    assert!(
                        curve.slope >= 0.2 && rise_at_base(&curve) >= 0.2,
                        "{curve:?}"
                    );
                    let samples: Vec<f32> =
                        (0..=100).map(|i| curve.value(i as f32 * 0.01)).collect();
                    assert!(samples.windows(2).all(|w| w[1] > w[0]), "{curve:?}");
                    // Still the best such curve, so it ends up near the pixels.
                    assert!((curve.value(1.0) - 0.7).abs() < 0.12, "{curve:?}");
                }
            }
        }
    }

    #[test]
    fn falling_curve_stays_invertible_past_its_turning_point() {
        let curve = GrayCurve {
            bend: -0.6,
            slope: 0.9,
            top: 1.2,
            step: 0.0,
        };
        let samples: Vec<f32> = (0..=100)
            .map(|i| curve.equivalent(i as f32 * 0.02))
            .collect();
        assert!(samples.iter().all(|v| v.is_finite()));
        assert!(samples.windows(2).all(|w| w[1] > w[0]));
    }

    #[test]
    fn neutrals_stay_neutral_at_every_density() {
        let e = est();
        for i in 1..=12 {
            let p = positive(
                pixel(neutral(i as f32 * 0.1, &e.gray)),
                &e,
                &Adjust::default(),
            );
            assert!((p[0] / p[1] - 1.0).abs() < 2e-3, "{p:?}");
            assert!((p[2] / p[1] - 1.0).abs() < 2e-3, "{p:?}");
        }
    }

    #[test]
    fn denser_film_is_brighter_and_the_anchor_sets_exposure() {
        let e = est();
        let at =
            |g: f32, e: &Estimate| positive(pixel(neutral(g, &e.gray)), e, &Adjust::default())[1];
        assert!(at(1.0, &e) > at(0.5, &e));
        assert!(at(0.5, &e) > at(0.1, &e));
        let darker = Estimate {
            anchor: e.anchor + GAMMA_REF * LOG10_2,
            ..e.clone()
        };
        assert!((at(0.8, &e) / at(0.8, &darker) - 2.0).abs() < 1e-2);
    }

    #[test]
    fn the_black_point_darkens_shadows_and_keeps_the_anchor_and_neutrals() {
        let plain = est();
        let e = Estimate {
            black: 0.1,
            ..est()
        };
        let at = |g: f32, e: &Estimate, a: &Adjust| positive(pixel(neutral(g, &e.gray)), e, a);
        let none = Adjust::default();
        // Light at the anchor stays put, and shadows lose the most.
        let ratio = |g: f32| at(g, &e, &none)[1] / at(g, &plain, &none)[1];
        let toe = |g: f32| g - TOE_AMOUNT * (-g / TOE_SCALE).exp();
        let anchor_g = (0..2000)
            .map(|i| i as f32 * 0.001)
            .find(|&g| toe(g) >= e.anchor)
            .unwrap();
        assert!((ratio(anchor_g) - 1.0).abs() < 1e-2, "{}", ratio(anchor_g));
        assert!(ratio(0.3) < ratio(0.6) && ratio(0.6) < 1.0);
        // The frame's darkest light keeps the share that isn't subtracted.
        let dark_g = (0..2000)
            .map(|i| i as f32 * 0.001)
            .find(|&g| light(g, e.anchor) >= e.black)
            .unwrap();
        let kept = at(dark_g, &e, &none)[1] / e.black;
        let want = (1.0 - BLACK_SHARE) / (1.0 - BLACK_SHARE * e.black);
        assert!((kept - want).abs() < 2e-2, "{kept} {want}");
        // Darker than the black point rolls off toward black, never negative or 0, and keeps
        // its order, whatever the sliders say.
        let warm = Adjust {
            exposure: 50.0,
            temperature: 100.0,
            ..Adjust::default()
        };
        let deep = [-0.2, -0.1, 0.0, 0.05].map(|g| at(g, &e, &warm));
        for pair in deep.windows(2) {
            assert!(
                (0..3).all(|c| 0.0 < pair[0][c] && pair[0][c] < pair[1][c]),
                "{deep:?}"
            );
        }
        // A stop of exposure still doubles the light, shadows included.
        let stop = Adjust {
            exposure: 100.0 / EXPOSURE_EV_RANGE,
            ..Adjust::default()
        };
        for g in [0.3, 0.8] {
            let doubled = at(g, &e, &stop)[1] / at(g, &e, &none)[1];
            assert!((doubled - 2.0).abs() < 1e-3, "{doubled}");
        }
        for i in 3..=12 {
            let p = at(i as f32 * 0.1, &e, &none);
            assert!((p[0] / p[1] - 1.0).abs() < 5e-3, "{p:?}");
            assert!((p[2] / p[1] - 1.0).abs() < 5e-3, "{p:?}");
        }
    }

    #[test]
    fn light_darker_than_the_picture_rolls_off_to_black_without_clipping() {
        let black = 0.06;
        // From the darkest picture up, the plain subtraction.
        for l in [2.0 * black, 0.3, 1.0] {
            assert!((minus_black(l, black) - (l - black)).abs() < 1e-6);
        }
        // Below, it meets that line smoothly, keeps its order and reaches 0 only with no light.
        let d = 1e-3;
        let slope = (minus_black(2.0 * black, black) - minus_black(2.0 * black - d, black)) / d;
        assert!((slope - 1.0).abs() < 1e-2, "{slope}");
        let rolled = [0.0, 0.01, 0.03, black, 0.1].map(|l| minus_black(l, black));
        assert_eq!(rolled[0], 0.0);
        assert!(rolled.windows(2).all(|w| w[0] < w[1]), "{rolled:?}");
        // No black point: light as it is.
        assert_eq!(minus_black(0.02, 0.0), 0.02);
        // Bare film under a frame whose darkest picture sits well above it, as on a thin
        // negative of a scene without shadows, stays above 0.
        let e = Estimate {
            black: 0.12,
            ..est()
        };
        let film = positive(e.base_rgb, &e, &Adjust::default());
        assert!(film.iter().all(|&v| v > 1e-3), "{film:?}");
    }

    #[test]
    fn a_frame_measures_its_black_from_its_darkest_picture() {
        // Neutral frames: the same highlights over shadows near the base, or well above it.
        let frame = |shadow: f32| -> Vec<[f32; 3]> {
            (0..10000)
                .map(|i| neutral(shadow + (1.1 - shadow) * (i % 100) as f32 / 99.0, &CURVES))
                .collect()
        };
        let black = |density: &[[f32; 3]]| {
            let anchor = fit_anchor(density, &CURVES);
            (fit_black(density, &CURVES, anchor), anchor)
        };
        let (deep, _) = black(&frame(0.05));
        let (flat, anchor) = black(&frame(0.4));
        assert!(flat > 3.0 * deep, "{deep} {flat}");
        assert!((flat - light(0.4, anchor)).abs() < 0.1 * flat, "{flat}");
        // A few stray dark pixels and bare film don't set it.
        let mut stray = frame(0.4);
        for d in stray.iter_mut().take(20) {
            *d = neutral(0.05, &CURVES);
        }
        for d in stray.iter_mut().skip(20).take(500) {
            *d = [0.0; 3];
        }
        let (with_stray, _) = black(&stray);
        assert!((with_stray / flat - 1.0).abs() < 0.1, "{with_stray} {flat}");
        assert_eq!(fit_black(&[], &CURVES, 0.7), 0.0);
    }

    #[test]
    fn black_and_white_counts_black_from_the_film_base() {
        let scan = synthetic_scan();
        let hints = |film| Hints {
            film: Some(film),
            ..Hints::default()
        };
        assert_eq!(estimate(&scan, &hints(Film::Bw)).black, 0.0);
        let color = estimate(&scan, &hints(Film::Color)).black;
        assert!(color > 0.0 && color < 1.0, "{color}");
    }

    #[test]
    fn sliders_are_per_channel_gains() {
        let e = est();
        let px = [0.1, 0.1, 0.1];
        let base = positive(px, &e, &Adjust::default());
        let ev = |a: Adjust| {
            let p = positive(px, &e, &a);
            [0, 1, 2].map(|c| (p[c] / base[c]).log2())
        };
        let full_exposure = ev(Adjust {
            exposure: 100.0,
            ..Adjust::default()
        });
        assert!(full_exposure
            .iter()
            .all(|v| (v - EXPOSURE_EV_RANGE).abs() < 1e-3));
        let warm = ev(Adjust {
            temperature: 100.0,
            ..Adjust::default()
        });
        assert!(warm[0] > 0.0 && warm[2] < 0.0 && warm[1].abs() < 1e-4);
        let magenta = ev(Adjust {
            tint: 100.0,
            ..Adjust::default()
        });
        assert!(magenta[1] < 0.0 && magenta[0] > 0.0 && magenta[2] > 0.0);
    }

    #[test]
    fn saturation_keeps_neutrals_and_luminance() {
        let gray = saturate([0.4, 0.4, 0.4], 2.0);
        assert!(gray.iter().all(|v| (v - 0.4).abs() < 1e-6));
        let c = [0.5, 0.3, 0.2];
        let s = saturate(c, 1.5);
        let luma = |p: [f32; 3]| p.iter().zip(REC2020_LUMA).map(|(v, w)| v * w).sum::<f32>();
        assert!((luma(c) - luma(s)).abs() < 1e-5);
        assert!(s[0] - s[2] > c[0] - c[2]);
        let bw = Adjust {
            saturation: -100.0,
            ..Adjust::default()
        };
        assert_eq!(bw.saturation_gain(), 0.0);
    }

    /// 400x300: bright base border, frame with a neutral density gradient inside.
    fn synthetic_scan() -> Rgb32 {
        let (w, h) = (400, 300);
        let mut scan = Rgb32::new(w, h);
        for y in 0..h {
            for x in 0..w {
                let inside = (40..360).contains(&x) && (30..270).contains(&y);
                let d = if inside {
                    neutral(0.2 + 0.8 * (x - 40) as f32 / 320.0, &CURVES)
                } else {
                    [0.0; 3]
                };
                let i = (y * w + x) * 3;
                scan.data[i..i + 3].copy_from_slice(&pixel(d));
            }
        }
        scan
    }

    #[test]
    fn estimate_finds_base_and_measures_the_center_on_synthetic_scan() {
        let e = estimate(&synthetic_scan(), &Hints::default());
        for (got, want) in e.base_rgb.iter().zip(BASE) {
            assert!((got - want).abs() < 0.01, "base {:?}", e.base_rgb);
        }
        assert_eq!(e.area, NRect::centered(DEFAULT_AREA_PERCENT / 100.0));
        let hints = Hints {
            area_percent: Some(60.0),
            ..Hints::default()
        };
        assert_eq!(
            estimate(&synthetic_scan(), &hints).area,
            NRect::centered(0.6)
        );
    }

    #[test]
    fn estimate_is_repeatable() {
        let scan = synthetic_scan();
        assert_eq!(
            estimate(&scan, &Hints::default()),
            estimate(&scan, &Hints::default())
        );
    }

    #[test]
    fn fit_recovers_the_gray_curve_of_a_neutral_scene() {
        let e = estimate_on(&synthetic_scan(), &Hints::default());
        for (got, want) in e.gray.iter().zip(CURVES) {
            for g in [0.3, 0.6, 0.9] {
                assert!(
                    (got.value(g) - want.value(g)).abs() < 0.02,
                    "{got:?} at {g}"
                );
            }
        }
    }

    #[test]
    fn fit_recovers_a_film_away_from_the_starting_curves() {
        // A film whose blue runs 0.13 under the starting curve at a density of 1, and red 0.04:
        // the fit has to leave the start and follow the frame.
        let film = [[-0.2008, 0.9564], [0.1883, 0.8340]].map(|[bend, slope]| GrayCurve {
            bend,
            slope,
            top: 1.2,
            step: 0.0,
        });
        let scene: Vec<_> = (0..8000)
            .map(|i| neutral(0.15 + 1.05 * (i % 100) as f32 / 100.0, &film))
            .collect();
        let gray = fit_gray(&scene);
        for (got, want) in gray.iter().zip(film) {
            for g in [0.3, 0.6, 0.9, 1.1] {
                assert!(
                    (got.value(g) - want.value(g)).abs() < 0.02,
                    "{got:?} at {g}"
                );
            }
        }
    }

    /// Grays of a film with these curves, from 0.15 to 1.2 above the base.
    fn gray_scene(film: &[GrayCurve; 2]) -> Vec<[f32; 3]> {
        (0..8000)
            .map(|i| neutral(0.15 + 1.05 * (i % 100) as f32 / 100.0, film))
            .collect()
    }

    #[test]
    fn demosaic_gains_make_the_film_base_gray() {
        let scan = scan_in_holder(true);
        let base = read_base(&scan, &Hints::default()).rgb;
        let gains = demosaic_gains(&scan);
        for c in 0..3 {
            assert!((gains[c] * base[c] - base[1]).abs() < 1e-6, "{gains:?}");
        }
        assert!(gains[0] > 1.1 && gains[2] > 1.1, "{gains:?}");
    }

    #[test]
    fn demosaic_gains_stay_within_bounds_whatever_the_scan() {
        let flat = |rgb: [f32; 3]| Rgb32 {
            width: 60,
            height: 40,
            data: rgb.repeat(60 * 40),
        };
        for (rgb, gains) in [
            ([0.5, 0.5, 0.5], [1.0, 1.0, 1.0]),
            ([0.8, 0.4, 0.2], [0.5, 1.0, 2.0]),
            // A light that a channel hardly sees, and one that others hardly see.
            ([0.8, 0.4, 0.01], [0.5, 1.0, 4.0]),
            ([0.8, 0.01, 0.4], [0.25, 1.0, 0.25]),
            // Nothing recorded in one channel, in green or in any.
            ([0.8, 0.4, 0.0], [0.5, 1.0, 4.0]),
            ([0.8, 0.0, 0.4], [0.25, 1.0, 0.25]),
            ([0.0; 3], [1.0; 3]),
        ] {
            assert_eq!(demosaic_gains(&flat(rgb)), gains, "{rgb:?}");
        }
        for (width, height) in [(1, 1), (3, 200)] {
            let mut tiny = flat([0.8, 0.4, 0.2]);
            tiny.data.truncate(width * height * 3);
            (tiny.width, tiny.height) = (width, height);
            assert!(demosaic_gains(&tiny)
                .iter()
                .all(|g| (0.25..=4.0).contains(g)));
        }
    }

    fn rise_at_base(curve: &GrayCurve) -> f32 {
        curve.slope + curve.step / GRAY_STEP_DENSITY
    }

    #[test]
    fn fit_follows_a_film_that_steps_beside_the_base() {
        let scene = gray_scene(&STEPPED);
        let gray = fit_gray(&scene);
        assert!(gray[0].step < -0.005 && gray[1].step > 0.005, "{gray:?}");
        for (layer, c) in [(0, 0), (1, 2)] {
            let points: Vec<_> = scene.iter().map(|p| (p[1], p[c])).collect();
            let plain = fit_curve(&points, GRAY_PRIOR[layer], None);
            let miss = |curve: &GrayCurve, g| (curve.value(g) - STEPPED[layer].value(g)).abs();
            // The pull keeps part of the step out, so the deep shadows come closer to gray than
            // without one, not all the way.
            for g in [0.05, 0.1, 0.15, 0.2, 0.3] {
                let (with, without) = (miss(&gray[layer], g), miss(&plain, g));
                assert!(with < 0.75 * without, "{with} {without} at {g}");
            }
            for g in [0.6, 0.9, 1.1] {
                assert!(miss(&gray[layer], g) < 0.006, "{:?} at {g}", gray[layer]);
            }
        }
    }

    #[test]
    fn colored_shadows_do_not_draw_the_step() {
        // Twice as many shadows as grays, a little cyan: near enough to gray for the search's
        // first rounds to take them in. A step fitted from there on follows them, and keeps them.
        let shadows = (0..16000).map(|i| {
            let d = neutral(0.15 + 0.25 * (i % 100) as f32 / 100.0, &CURVES);
            [d[0] - 0.07, d[1], d[2] + 0.07]
        });
        let gray = fit_gray(
            &gray_scene(&CURVES)
                .into_iter()
                .chain(shadows)
                .collect::<Vec<_>>(),
        );
        for (got, want) in gray.iter().zip(CURVES) {
            let (got, want) = (got.value(0.2), want.value(0.2));
            assert!((got - want).abs() < 0.01, "{got} for {want}");
        }
    }

    #[test]
    fn a_curve_saved_without_a_step_has_none() {
        let saved = r#"{"bend": -0.15, "slope": 0.9, "top": 1.2}"#;
        let curve: GrayCurve = serde_json::from_str(saved).unwrap();
        assert_eq!(curve, CURVES[0]);
    }

    #[test]
    fn a_step_goes_one_way_and_only_so_far() {
        // The other way round, red early and blue late: no step.
        let film = [0, 1].map(|c| GrayCurve {
            step: -STEPPED[c].step,
            ..CURVES[c]
        });
        for curve in fit_gray(&gray_scene(&film)) {
            assert_eq!(curve.step, 0.0);
        }
        // Three times the largest step.
        let film = [0, 1].map(|c| GrayCurve {
            step: 4.0 * STEPPED[c].step,
            ..CURVES[c]
        });
        let [red, blue] = fit_gray(&gray_scene(&film));
        assert!(red.step >= -0.04 && blue.step <= 0.04, "{red:?} {blue:?}");
        assert_eq!(blue.step, 0.04);
    }

    #[test]
    fn a_step_leaves_the_curve_rising_from_the_base() {
        // A flat red layer with a large step would fall below 0 beside the base.
        let film = [
            GrayCurve {
                bend: 0.1,
                slope: 0.6,
                top: 1.2,
                step: -0.04,
            },
            CURVES[1],
        ];
        assert!(rise_at_base(&film[0]) < 0.0);
        let red = fit_gray(&gray_scene(&film))[0];
        assert!(red.step < 0.0, "{red:?}");
        assert!((rise_at_base(&red) - 0.2).abs() < 1e-3, "{red:?}");
        let samples: Vec<f32> = (0..=200)
            .map(|i| red.equivalent(i as f32 * 0.0005))
            .collect();
        assert!(samples.windows(2).all(|w| w[1] > w[0]));
    }

    #[test]
    fn crosstalk_and_saturation_are_the_fitted_values() {
        // Straight gray curves pass density differences to the correction as they are: here red
        // 0.1 over green and blue 0.2 under it.
        let straight = [GrayCurve {
            bend: 0.0,
            slope: 1.0,
            top: 2.0,
            step: 0.0,
        }; 2]
            .map(GrayInverse::new);
        let (x, y) = (0.1, -0.2);
        // The model's values, written out: a swapped row or a flipped sign changes the result.
        let green = 0.5 + 0.1645 * x - 0.1247 * y;
        let want = [
            green + 1.2493 * x + 0.1800 * y,
            green,
            green - 0.0064 * x + 1.6991 * y,
        ];
        let got = equivalent_density([0.6, 0.5, 0.3], &straight);
        for (got, want) in got.iter().zip(want) {
            assert!((got - want).abs() < 1e-5, "{got} for {want}");
        }
        // A neutral has no differences to correct.
        for e in equivalent_density([0.5; 3], &straight) {
            assert!((e - 0.5).abs() < 1e-6, "{e}");
        }
        assert!((Adjust::default().saturation_gain() - 0.97).abs() < 1e-6);
    }

    #[test]
    fn a_dominant_color_does_not_capture_the_fit() {
        // Mostly one strong color, with far fewer grays: a meadow under a small sky.
        let meadow = (0..12000).map(|i| {
            let d = neutral(0.2 + 0.9 * (i % 100) as f32 / 100.0, &CURVES);
            [d[0] + 0.25, d[1], d[2] - 0.25]
        });
        let sky = (0..2000).map(|i| neutral(0.5 + 0.65 * (i % 100) as f32 / 100.0, &CURVES));
        let gray = fit_gray(&meadow.chain(sky).collect::<Vec<_>>());
        for (got, want) in gray.iter().zip(CURVES) {
            let (got, want) = (got.value(1.0), want.value(1.0));
            assert!((got - want).abs() < 0.03, "{got} {want}");
        }
    }

    #[test]
    fn fit_falls_back_to_the_prior_without_evidence() {
        for density in [Vec::new(), vec![[0.01, 0.01, 0.01]; 500]] {
            let gray = fit_gray(&density);
            assert_eq!([gray[0].bend, gray[0].slope], GRAY_PRIOR[0]);
            assert_eq!([gray[1].bend, gray[1].slope], GRAY_PRIOR[1]);
            assert_eq!([gray[0].step, gray[1].step], [0.0; 2]);
            assert!(fit_anchor(&density, &gray).is_finite() || density.is_empty());
        }
    }

    #[test]
    fn anchor_balances_highlights_and_scene_average() {
        // Same small highlights, more of the scene dense: the frame is exposed darker.
        let low_key = |share: usize| -> Vec<[f32; 3]> {
            (0..10000)
                .map(|i| {
                    let g = match i % 100 {
                        0..=1 => 1.2,
                        n if n < share => 0.8,
                        _ => 0.1,
                    };
                    neutral(g, &CURVES)
                })
                .collect()
        };
        let dark = fit_anchor(&low_key(10), &CURVES);
        let bright = fit_anchor(&low_key(70), &CURVES);
        assert!(bright > dark + 0.1, "{dark} {bright}");
    }

    #[test]
    fn holder_edge_does_not_set_exposure() {
        let clean = synthetic_scan();
        let mut held = clean.clone();
        let (w, h) = (held.width, held.height);
        for y in 0..h {
            for x in 0..w / 25 {
                held.data[(y * w + x) * 3..(y * w + x) * 3 + 3].copy_from_slice(&[0.002; 3]);
            }
        }
        let e = estimate(&held, &Hints::default());
        let want = estimate(&clean, &Hints::default()).anchor;
        assert!((e.anchor - want).abs() < 0.05, "{} {want}", e.anchor);
    }

    #[test]
    fn largest_rect_finds_the_biggest_block() {
        #[rustfmt::skip]
        let cells = [
            true,  false, false, false,
            false, true,  true,  true,
            false, true,  true,  true,
            false, false, true,  false,
        ];
        assert_eq!(largest_rect(&cells, 4, 4), Some((1, 1, 4, 3)));
        assert_eq!(largest_rect(&[false; 4], 2, 2), None);
    }

    /// A strip of film: clear edges with holes and markings, picture between them.
    fn film_strip() -> (Rgb32, Vec<NRect>) {
        let (w, h) = (600, 400);
        let mut scan = Rgb32::new(w, h);
        let mut flaws = Vec::new();
        for y in 0..h {
            for x in 0..w {
                // Detail everywhere in the picture, which is denser than clear film.
                let detail = ((x / 3 + y / 3) % 2) as f32 * 0.5;
                let d = if (60..340).contains(&y) {
                    [0.4 + detail; 3]
                } else {
                    [0.0; 3]
                };
                let i = (y * w + x) * 3;
                scan.data[i..i + 3].copy_from_slice(&pixel(d));
            }
        }
        let mut paint = |x0: usize, y0: usize, x1: usize, y1: usize, v: [f32; 3]| {
            for y in y0..y1 {
                for x in x0..x1 {
                    let i = (y * w + x) * 3;
                    scan.data[i..i + 3].copy_from_slice(&v);
                }
            }
            flaws.push(NRect::from_pixels(
                crate::image::Rect {
                    left: x0,
                    top: y0,
                    right: x1,
                    bottom: y1,
                },
                w,
                h,
            ));
        };
        // Sprocket holes along the top, and film markings printed along the bottom edge.
        for x in (20..600).step_by(60) {
            paint(x, 15, x + 24, 40, [1.0; 3]);
        }
        for x in (40..560).step_by(120) {
            paint(x, 350, x + 60, 375, pixel([0.7, 0.9, 1.0]));
        }
        (scan, flaws)
    }

    #[test]
    fn the_base_comes_from_even_film_clear_of_holes_and_markings() {
        let (scan, flaws) = film_strip();
        let read = detect_base(&scan);
        assert!(read.found);
        for (got, want) in read.rgb.iter().zip(BASE) {
            assert!((got - want).abs() < 0.005, "{:?}", read.rgb);
        }
        let a = read.area;
        for f in flaws {
            let apart = a.x1 <= f.x0 || f.x1 <= a.x0 || a.y1 <= f.y0 || f.y1 <= a.y0;
            assert!(apart, "{a:?} overlaps {f:?}");
        }
    }

    /// Picture to every edge, as a holder cut tight to the frame shows it: detail everywhere, the
    /// thinnest of it 0.2 above the base.
    fn picture_only() -> Rgb32 {
        let (w, h) = (400, 300);
        let mut scan = Rgb32::new(w, h);
        for y in 0..h {
            for x in 0..w {
                let d = 0.2 + ((x * 7 + y * 13) % 11) as f32 * 0.08;
                let i = (y * w + x) * 3;
                scan.data[i..i + 3].copy_from_slice(&pixel([d; 3]));
            }
        }
        scan
    }

    #[test]
    fn a_scan_without_clear_film_says_so() {
        assert!(!detect_base(&picture_only()).found);
    }

    /// Asserts each channel of `got` is within 1% of `want`.
    fn assert_near(got: [f32; 3], want: [f32; 3]) {
        for (g, w) in got.iter().zip(want) {
            assert!((g / w - 1.0).abs() < 0.01, "{got:?} against {want:?}");
        }
    }

    #[test]
    fn a_base_guessed_without_clear_film_is_no_darker_than_the_picture() {
        let read = read_base(&picture_only(), &Hints::default());
        assert!(!read.found);
        assert_near(read.rgb, pixel([0.2; 3]));
        // The thinnest film is kept, for a roll to set its floor.
        assert_near(read.picture.unwrap(), pixel([0.2; 3]));
    }

    #[test]
    fn an_even_strip_darker_than_the_picture_is_not_clear_film() {
        // Falloff at the scan's edge: even, along a whole side, and denser than any picture.
        let mut scan = picture_only();
        for y in 0..scan.height {
            for x in 0..12 {
                let i = (y * scan.width + x) * 3;
                scan.data[i..i + 3].copy_from_slice(&pixel([0.35; 3]));
            }
        }
        assert!(detect_base(&scan).found, "the strip passes for clear film");
        let read = read_base(&scan, &Hints::default());
        assert!(!read.found);
        assert_near(read.rgb, pixel([0.2; 3]));
        assert_eq!(estimate_on(&scan, &Hints::default()).base_rgb, read.rgb);
        assert!(!read_frame(&scan, &Hints::default()).base_found);
    }

    /// [`read_base`] without the picture it measured, as [`detect_base`] gives it.
    fn base_only(scan: &Rgb32, hints: &Hints) -> BaseReading {
        BaseReading {
            picture: None,
            ..read_base(scan, hints)
        }
    }

    #[test]
    fn the_floor_leaves_a_base_read_right_where_it_is() {
        let scan = synthetic_scan();
        assert_eq!(base_only(&scan, &Hints::default()), detect_base(&scan));
        let (scan, _) = film_strip();
        assert_eq!(base_only(&scan, &Hints::default()), detect_base(&scan));
        // Clear film in the measured area, its grain reaching past the base's median.
        let scan = with_grain(scan, 0.04);
        let read = detect_base(&scan);
        assert!(read.found);
        assert_eq!(base_only(&scan, &Hints::default()), read);
    }

    #[test]
    fn a_drawn_area_sets_the_floor_and_a_tiny_one_sets_none() {
        let scan = picture_only();
        let drawn = |x0, x1| Hints {
            analysis: Some(NRect {
                x0,
                y0: x0,
                x1,
                y1: x1,
            }),
            ..Hints::default()
        };
        assert_near(read_base(&scan, &drawn(0.2, 0.8)).rgb, pixel([0.2; 3]));
        // A twentieth of each side holds too few pixels for a floor.
        assert_eq!(read_base(&scan, &drawn(0.5, 0.55)), detect_base(&scan));
    }

    /// A value in −1…1 that differs from pixel to pixel and channel to channel, like grain.
    fn grain(x: usize, y: usize, c: usize) -> f32 {
        let mut v = (x as u32)
            .wrapping_mul(73_856_093)
            .wrapping_add((y as u32).wrapping_mul(19_349_663))
            .wrapping_add((c as u32).wrapping_mul(83_492_791));
        v ^= v >> 15;
        v = v.wrapping_mul(0x2c1b_3c6d);
        v ^= v >> 12;
        (v % 2001) as f32 / 1000.0 - 1.0
    }

    /// Makes every pixel vary by up to `share` of its value.
    fn with_grain(mut scan: Rgb32, share: f32) -> Rgb32 {
        let w = scan.width;
        for (i, px) in scan.data.as_chunks_mut::<3>().0.iter_mut().enumerate() {
            for (c, v) in px.iter_mut().enumerate() {
                *v *= 1.0 + share * grain(i % w, i / w, c);
            }
        }
        scan
    }

    #[test]
    fn light_through_holes_that_did_not_clip_is_not_the_base() {
        let (mut scan, _) = film_strip();
        // The same holes on a darker scan: brighter than the film, and as even.
        let light = BASE.map(|v| v * 2.0);
        for px in scan.data.as_chunks_mut::<3>().0 {
            if px[0] >= 1.0 {
                *px = light;
            }
        }
        let read = detect_base(&scan);
        assert!(read.found);
        for (got, want) in read.rgb.iter().zip(BASE) {
            assert!((got - want).abs() < 0.005, "{:?}", read.rgb);
        }
        // The light through the holes is brighter than any film, but it doesn't raise the base,
        // even with all of them measured.
        assert_eq!(base_only(&scan, &Hints::default()), read);
        let whole = Hints {
            area_percent: Some(100.0),
            ..Hints::default()
        };
        assert_eq!(base_only(&scan, &whole), read);
    }

    #[test]
    fn a_bright_patch_barely_above_the_rest_is_not_taken_for_a_hole() {
        // Even film with short patches a little clearer: nothing says the rest is film base.
        let (w, h) = (400, 300);
        let mut scan = Rgb32::new(w, h);
        for y in 0..h {
            for x in 0..w {
                let d = if x % 40 < 28 && y < 20 { 0.0 } else { 0.05 };
                let i = (y * w + x) * 3;
                scan.data[i..i + 3].copy_from_slice(&pixel([d; 3]));
            }
        }
        assert!(!detect_base(&scan).found);
    }

    #[test]
    fn the_base_is_found_on_grainy_film() {
        let (scan, flaws) = film_strip();
        let scan = with_grain(scan, 0.04);
        let read = detect_base(&scan);
        assert!(read.found);
        for (got, want) in read.rgb.iter().zip(BASE) {
            assert!((got - want).abs() < 0.01, "{:?}", read.rgb);
        }
        let a = read.area;
        for f in flaws {
            let apart = a.x1 <= f.x0 || f.x1 <= a.x0 || a.y1 <= f.y0 || f.y1 <= a.y0;
            assert!(apart, "{a:?} overlaps {f:?}");
        }
    }

    #[test]
    fn the_base_is_found_on_film_too_grainy_for_even_quarters() {
        // Grain that leaves many cells' quarters uneven, so no long patch of even cells forms.
        let (scan, flaws) = film_strip();
        let scan = with_grain(scan, 0.11);
        let read = detect_base(&scan);
        assert!(read.found);
        for (got, want) in read.rgb.iter().zip(BASE) {
            assert!((got - want).abs() < 0.01, "{:?}", read.rgb);
        }
        let a = read.area;
        for f in flaws {
            let apart = a.x1 <= f.x0 || f.x1 <= a.x0 || a.y1 <= f.y0 || f.y1 <= a.y0;
            assert!(apart, "{a:?} overlaps {f:?}");
        }
    }

    #[test]
    fn a_line_of_grainy_picture_along_the_edge_is_not_the_base() {
        // A scan filled by coarse-grained picture, whose brightest part is one line of cells
        // along the top: it passes cell by cell, but nothing says it's clear film.
        let (w, h) = (1500, 1000);
        let mut scan = Rgb32::new(w, h);
        for y in 0..h {
            for x in 0..w {
                let d = if y < 10 {
                    // Texture too coarse to average out over a quarter, but within its grain.
                    0.3 + ((x / 5) % 2) as f32 * 0.02
                } else {
                    0.6 + ((x / 7 + y / 7) % 2) as f32 * 0.5
                };
                let i = (y * w + x) * 3;
                scan.data[i..i + 3].copy_from_slice(&pixel([d; 3]));
            }
        }
        assert!(!detect_base(&with_grain(scan, 0.14)).found);
    }

    #[test]
    fn clear_film_beside_a_square_picture_is_found_inside_the_measured_area() {
        // A square picture in a 3:2 scan: the film beside it lies well inside the scan, where
        // the measured area and the picture of a wider frame would be.
        let (w, h) = (600, 400);
        let mut scan = Rgb32::new(w, h);
        for y in 0..h {
            for x in 0..w {
                let d = if !(110..490).contains(&x) {
                    3.0 // the holder
                } else if (140..460).contains(&x) {
                    0.4 + ((x / 3 + y / 3) % 2) as f32 * 0.5
                } else {
                    0.0
                };
                let i = (y * w + x) * 3;
                scan.data[i..i + 3].copy_from_slice(&pixel([d; 3]));
            }
        }
        let read = detect_base(&scan);
        assert!(read.found);
        assert!((read.rgb[1] - BASE[1]).abs() < 0.005, "{:?}", read.rgb);
        let measured = NRect::centered(DEFAULT_AREA_PERCENT / 100.0);
        assert!(read.area.x0 > measured.x0 && read.area.x1 < measured.x1);
    }

    #[test]
    fn a_short_patch_of_clear_film_is_not_passed_over_for_a_smooth_shadow() {
        // A clear corner too short to trust, and a long smooth shadow at the foot, denser than
        // it by more than a hole's light would be: the corner is still the best guess.
        let (w, h) = (1500, 1000);
        let mut scan = Rgb32::new(w, h);
        for y in 0..h {
            for x in 0..w {
                let d = if x < 100 && y < 70 {
                    0.0
                } else if y >= 980 && x < 300 {
                    0.2
                } else {
                    // Coarse enough that it doesn't average out over a cell's quarters.
                    0.4 + ((x / 7 + y / 7) % 2) as f32 * 0.5
                };
                let i = (y * w + x) * 3;
                scan.data[i..i + 3].copy_from_slice(&pixel([d; 3]));
            }
        }
        let read = detect_base(&scan);
        assert!(!read.found);
        assert!((read.rgb[1] - BASE[1]).abs() < 0.005, "{:?}", read.rgb);
    }

    #[test]
    fn a_short_smooth_patch_of_grainy_picture_is_not_the_base() {
        // Wide enough for cells of 8 pixels, whose quarters average the grain out.
        let (w, h) = (1200, 900);
        let mut scan = Rgb32::new(w, h);
        for y in 0..h {
            for x in 0..w {
                // Picture with detail everywhere, but for a smooth shadow at the left edge.
                let d = if x < 120 && (300..435).contains(&y) {
                    0.0
                } else {
                    0.2 + ((x * 7 + y * 13) % 11) as f32 * 0.08
                };
                let i = (y * w + x) * 3;
                scan.data[i..i + 3].copy_from_slice(&pixel([d; 3]));
            }
        }
        assert!(!detect_base(&with_grain(scan, 0.04)).found);
    }

    #[test]
    fn the_negative_view_shows_clear_film_bright_and_frames_it_like_the_positive() {
        let scan = synthetic_scan();
        let mut s = Settings::new(estimate(&scan, &Hints::default()), Adjust::default());
        s.adjust.rotate = 1;
        s.adjust.flip_h = true;
        let (positive, negative) = (convert(&scan, &s), negative_with(&scan, &s, None));
        assert_eq!(
            (negative.width, negative.height),
            (positive.width, positive.height)
        );
        // Clear film shows at one level, in the mask's color on color film and gray on black
        // and white, and denser film is darker in every channel.
        let clear = |film: Film| {
            let mut s = s.clone();
            s.estimate.film = film;
            let base = Rgb32 {
                width: 1,
                height: 1,
                data: s.estimate.base_rgb.to_vec(),
            };
            negative_with(&base, &s, None).get(0, 0)
        };
        let (color, bw) = (clear(Film::Color), clear(Film::Bw));
        for c in 0..3 {
            assert!((bw[c] - NEGATIVE_BASE_LEVEL).abs() < 1e-5, "{bw:?}");
            assert!((color[c] - NEGATIVE_BASE_LEVEL * NEGATIVE_MASK_RGB[c]).abs() < 1e-5);
        }
        let brightest = negative.pixels().map(|p| p[0]).fold(0.0, f32::max);
        let darkest = negative.pixels().map(|p| p[0]).fold(f32::MAX, f32::min);
        assert!(darkest < brightest * 0.5, "{darkest} {brightest}");
    }

    #[test]
    fn a_part_from_the_full_scan_shows_what_the_whole_picture_shows_there() {
        let scan = synthetic_scan();
        let kept = Scan16::new(&scan);
        let mut s = Settings::new(estimate(&scan, &Hints::default()), Adjust::default());
        s.adjust.crop = Some(NRect {
            x0: 0.1,
            y0: 0.2,
            x1: 0.9,
            y1: 0.8,
        });
        s.adjust.straighten = 2.0;
        let near = |a: &Rgb32, b: &Rgb32| {
            assert_eq!((a.width, a.height), (b.width, b.height));
            for (a, b) in a.data.iter().zip(&b.data) {
                assert!((a - b).abs() < 0.01 * b.abs().max(0.05), "{a} {b}");
            }
        };
        for (rotate, flip_h) in [(0, false), (1, false), (2, true), (3, true)] {
            (s.adjust.rotate, s.adjust.flip_h) = (rotate, flip_h);
            for negative in [false, true] {
                let whole = if negative {
                    negative_with(&scan, &s, None)
                } else {
                    convert(&scan, &s)
                };
                near(
                    &part_with(&kept, &s, None, NRect::FULL, usize::MAX, negative),
                    &whole,
                );
                // The right half of the picture as shown.
                let half = NRect {
                    x0: 0.5,
                    ..NRect::FULL
                };
                let want = whole.crop(half.to_pixels(whole.width, whole.height));
                near(
                    &part_with(&kept, &s, None, half, usize::MAX, negative),
                    &want,
                );
            }
        }
        // The part is framed by the preview's pixels, so it lies over the preview exactly.
        let mut odd = s.clone();
        odd.adjust = Adjust::default();
        odd.adjust.crop = Some(NRect {
            x0: 0.1003,
            y0: 0.0,
            x1: 0.7,
            y1: 1.0,
        });
        let preview = convert(&analysis_image(&scan), &odd);
        let over = part_with(&kept, &odd, None, NRect::FULL, usize::MAX, false);
        assert_eq!(
            (over.width, over.height),
            (
                preview.width * ANALYSIS_FACTOR,
                preview.height * ANALYSIS_FACTOR
            )
        );
        // A part too large for the size asked is averaged down by a whole factor.
        s.adjust = Adjust::default();
        let whole = convert(&scan, &s);
        let small = part_with(&kept, &s, None, NRect::FULL, whole.width / 2, false);
        assert_eq!(small.width, whole.width / 2);
    }

    #[test]
    fn capture_gains_count_aperture_only_where_every_frame_records_one() {
        let c = |shutter_s, iso, f_number| Capture {
            shutter_s,
            iso,
            f_number,
        };
        let gains = capture_gains(&[c(0.25, 100.0, 8.0), c(0.5, 200.0, 4.0)]);
        assert_eq!(gains, [0.25 * 100.0 / 64.0, 0.5 * 200.0 / 16.0]);
        // A manual lens records no aperture.
        let gains = capture_gains(&[c(0.25, 100.0, 8.0), c(0.5, 100.0, 0.0)]);
        assert_eq!(gains, [25.0, 50.0]);
        // Without a shutter time and ISO on every frame, no frame's exposure can be compared.
        let gains = capture_gains(&[c(0.25, 100.0, 8.0), c(0.0, 100.0, 8.0)]);
        assert_eq!(gains, [1.0, 1.0]);
        let gains = capture_gains(&[c(0.25, 0.0, 8.0), c(0.5, 100.0, 8.0)]);
        assert_eq!(gains, [1.0, 1.0]);
    }

    fn roll_frame(
        base_rgb: [f32; 3],
        shutter_s: f32,
        found: bool,
        picture: Option<[f32; 3]>,
    ) -> FrameBase {
        FrameBase {
            base_rgb,
            found,
            picture,
            capture: Capture {
                shutter_s,
                iso: 100.0,
                f_number: 8.0,
            },
        }
    }

    #[test]
    fn a_roll_base_follows_each_frames_exposure() {
        // Twice the shutter time, twice the light from the same film base.
        let base = [0.25, 0.375, 0.125];
        let twice = base.map(|v| v * 2.0);
        let frames = [
            roll_frame(base, 0.25, true, None),
            roll_frame(twice, 0.5, true, None),
            roll_frame([0.9; 3], 0.25, true, None),
        ];
        let bases = roll_bases(&frames, &[true; 3]).unwrap();
        for (got, want) in bases.iter().zip([base, twice, base]) {
            assert_near(*got, want);
        }
        assert!(!differs_from_roll(frames[1].base_rgb, bases[1]));
        assert!(differs_from_roll(frames[2].base_rgb, bases[2]));
        // Only the frames chosen count.
        let bases = roll_bases(&frames, &[false, false, true]).unwrap();
        assert_near(bases[1], [1.8; 3]);
        assert_eq!(roll_bases(&frames, &[false; 3]), None);
    }

    #[test]
    fn without_clear_film_a_roll_base_is_no_darker_than_its_thinnest_film() {
        // A holder cut to the frame: each base is a guess, darker than film elsewhere on the roll.
        let guess = [0.1, 0.15, 0.05];
        let mut frames = [
            roll_frame(guess, 0.25, false, Some([0.2, 0.3, 0.1])),
            roll_frame(guess.map(|v| v * 2.0), 0.5, false, Some([0.5, 0.5, 0.25])),
            // Film from elsewhere, left out of the vote.
            roll_frame(guess, 0.25, false, Some([0.9; 3])),
        ];
        let bases = roll_bases(&frames, &[true, true, false]).unwrap();
        assert_near(bases[0], [0.25, 0.3, 0.125]);
        assert_near(bases[1], [0.5, 0.6, 0.25]);
        // Clear film on one frame sets the base, whatever lets more light through elsewhere.
        frames[1] = roll_frame([0.4, 0.5, 0.2], 0.5, true, Some([0.6, 0.6, 0.3]));
        let bases = roll_bases(&frames, &[false, true, false]).unwrap();
        assert_near(bases[0], [0.2, 0.25, 0.1]);
    }

    #[test]
    fn a_frame_far_from_its_roll_is_noticed() {
        let roll = [0.3, 0.4, 0.25];
        assert!(!differs_from_roll([0.306, 0.396, 0.252], roll));
        assert!(differs_from_roll([0.3, 0.45, 0.25], roll));
        assert_eq!(roll_difference([0.3, 0.45, 0.125], roll), Some((2, -0.5)));
        assert_eq!(roll_difference([0.45, 0.39, 0.25], roll).unwrap().0, 0);
    }

    #[test]
    fn glare_around_film_holes_does_not_set_the_base() {
        let mut scan = synthetic_scan();
        let (w, h) = (scan.width, scan.height);
        // A sprocket hole in the rebate with a brighter halo around it.
        for y in 0..h.min(20) {
            for x in 0..w {
                let dist = (x as i32 - 200).abs().max(y as i32 - 5);
                let v: [f32; 3] = if dist <= 3 {
                    [1.0; 3]
                } else if dist == 4 {
                    [0.6, 0.7, 0.5]
                } else {
                    continue;
                };
                scan.data[(y * w + x) * 3..(y * w + x) * 3 + 3].copy_from_slice(&v);
            }
        }
        let e = estimate(&scan, &Hints::default());
        assert!((e.base_rgb[1] - BASE[1]).abs() < 0.01, "{:?}", e.base_rgb);
    }

    #[test]
    fn hints_override_detection() {
        let scan = synthetic_scan();
        let corner = NRect {
            x0: 0.0,
            y0: 0.0,
            x1: 0.05,
            y1: 0.05,
        };
        let area = NRect {
            x0: 0.3,
            y0: 0.3,
            x1: 0.7,
            y1: 0.7,
        };
        let e = estimate(
            &scan,
            &Hints {
                analysis: Some(area),
                base: Some(corner),
                ..Hints::default()
            },
        );
        assert_eq!(e.area, area);
        assert_eq!(e.base_area, corner);
        assert!((e.base_rgb[1] - BASE[1]).abs() < 1e-3);
    }

    #[test]
    fn full_scan_is_kept_without_crop() {
        let scan = synthetic_scan();
        let s = Settings::new(estimate(&scan, &Hints::default()), Adjust::default());
        let out = convert(&scan, &s);
        assert_eq!((out.width, out.height), (400, 300));
        let rotated = convert(
            &scan,
            &Settings {
                adjust: Adjust {
                    rotate: 1,
                    ..Adjust::default()
                },
                ..s.clone()
            },
        );
        assert_eq!((rotated.width, rotated.height), (300, 400));
    }

    /// Pseudo-random in −1…1, the same on every run.
    fn noise(x: usize, y: usize, c: usize) -> f32 {
        let n = (x * 73_856_093) ^ (y * 19_349_663) ^ (c * 83_492_791);
        (n % 2001) as f32 / 1000.0 - 1.0
    }

    /// 400x300: clear film around a frame whose density is `scene` at (x, y), each channel then
    /// scaled by `gains`, as a scan's white balance would. Sensor noise differs per channel.
    fn scan_of(scene: impl Fn(usize, usize) -> [f32; 3], gains: [f32; 3]) -> Rgb32 {
        let (w, h) = (400, 300);
        let mut scan = Rgb32::new(w, h);
        for y in 0..h {
            for x in 0..w {
                let inside = (40..360).contains(&x) && (30..270).contains(&y);
                let d = if inside { scene(x, y) } else { [0.0; 3] };
                let d = [0, 1, 2].map(|c| d[c] + 0.01 * noise(x, y, c));
                let px = pixel(d);
                let i = (y * w + x) * 3;
                for c in 0..3 {
                    scan.data[i + c] = px[c] * gains[c];
                }
            }
        }
        scan
    }

    /// Silver density across the frame, slightly warmer in blue than red as silver can be.
    fn silver(x: usize, y: usize) -> [f32; 3] {
        let d = 0.15 + 0.95 * (x - 40) as f32 / 320.0 + 0.08 * (y as f32 / 9.0).sin();
        [0.99 * d, d, 1.02 * d]
    }

    const SCAN_GAINS: [[f32; 3]; 3] = [[1.0; 3], [2.1, 1.0, 0.55], [0.6, 1.0, 1.8]];

    #[test]
    fn black_and_white_is_detected_whatever_the_white_balance() {
        for gains in SCAN_GAINS {
            let scan = scan_of(silver, gains);
            let e = estimate_on(&scan, &Hints::default());
            assert_eq!(e.film, Film::Bw, "{gains:?}");
            assert_eq!(read_frame(&scan, &Hints::default()).film, Film::Bw);
        }
    }

    #[test]
    fn color_film_stays_color_even_on_a_gray_scene() {
        // Only grays, but on color film's gray curves: its dye layers rise at different rates.
        for gains in SCAN_GAINS {
            let gray_scene = scan_of(
                |x, _| neutral(0.2 + 0.8 * (x - 40) as f32 / 320.0, &CURVES),
                gains,
            );
            assert_eq!(
                estimate_on(&gray_scene, &Hints::default()).film,
                Film::Color,
                "{gains:?}"
            );
        }
        // Colored stripes across a neutral scene.
        let colorful = scan_of(
            |x, y| {
                let d = neutral(0.2 + 0.8 * (x - 40) as f32 / 320.0, &CURVES);
                if y % 40 < 14 {
                    [d[0] + 0.2, d[1], d[2] - 0.2]
                } else {
                    d
                }
            },
            [1.0; 3],
        );
        assert_eq!(estimate_on(&colorful, &Hints::default()).film, Film::Color);
    }

    #[test]
    fn a_frame_that_cant_tell_stays_color() {
        let blank = scan_of(|_, _| [0.5; 3], [1.0; 3]);
        assert_eq!(estimate_on(&blank, &Hints::default()).film, Film::Color);
    }

    #[test]
    fn a_chosen_film_type_overrides_detection() {
        let bw = scan_of(silver, [1.0; 3]);
        let as_color = Hints {
            film: Some(Film::Color),
            ..Hints::default()
        };
        assert_eq!(estimate_on(&bw, &as_color).film, Film::Color);
        assert_eq!(read_frame(&bw, &as_color).film, Film::Bw);
        let as_bw = Hints {
            film: Some(Film::Bw),
            ..Hints::default()
        };
        assert_eq!(estimate_on(&synthetic_scan(), &as_bw).film, Film::Bw);
    }

    #[test]
    fn measuring_again_keeps_the_film_type_unless_the_hints_choose() {
        let bw = scan_of(silver, [1.0; 3]);
        // Measured before as color, say with another area: it stays color, and says what it reads as.
        let (e, reading) = measure_frame(&bw, &Hints::default(), Some(Film::Color));
        assert_eq!((e.film, reading.film), (Film::Color, Film::Bw));
        assert!(reading.base_found);
        assert_eq!(
            e,
            estimate_on(
                &bw,
                &Hints {
                    film: Some(Film::Color),
                    ..Hints::default()
                }
            )
        );
        let as_bw = Hints {
            film: Some(Film::Bw),
            ..Hints::default()
        };
        assert_eq!(
            measure_frame(&bw, &as_bw, Some(Film::Color)).0.film,
            Film::Bw
        );
        assert_eq!(measure_frame(&bw, &Hints::default(), None).0.film, Film::Bw);
        assert_eq!(read_frame(&bw, &as_bw), reading);
    }

    #[test]
    fn black_and_white_is_gray_and_takes_only_exposure() {
        for gains in SCAN_GAINS {
            let scan = scan_of(silver, gains);
            let s = Settings::new(estimate_on(&scan, &Hints::default()), Adjust::default());
            let out = convert(&scan, &s);
            assert!(out.pixels().all(|p| p[0] == p[1] && p[1] == p[2]));
            // Denser film is a brighter positive.
            let at = |x: usize| out.get(x, 150)[1];
            assert!(at(330) > at(200) && at(200) > at(70));

            let colored = Adjust {
                temperature: 100.0,
                tint: -60.0,
                saturation: 80.0,
                ..Adjust::default()
            };
            let px = scan.get(200, 150);
            assert_eq!(
                positive(px, &s.estimate, &colored),
                positive(px, &s.estimate, &s.adjust)
            );
            let brighter = Adjust {
                exposure: 100.0 / EXPOSURE_EV_RANGE,
                ..Adjust::default()
            };
            let ratio =
                positive(px, &s.estimate, &brighter)[0] / positive(px, &s.estimate, &s.adjust)[0];
            assert!((ratio - 2.0).abs() < 1e-3, "{ratio}");
        }
    }

    #[test]
    fn black_and_white_doesnt_depend_on_the_scans_white_balance() {
        let convert_with_gains = |gains| {
            let scan = scan_of(silver, gains);
            let s = Settings::new(estimate_on(&scan, &Hints::default()), Adjust::default());
            convert(&scan, &s)
        };
        // Each channel's noise counts a little differently, so compare the frame as a whole.
        let mean = |img: &Rgb32| img.data.iter().sum::<f32>() / img.data.len() as f32;
        let plain = mean(&convert_with_gains([1.0; 3]));
        for gains in SCAN_GAINS {
            let other = mean(&convert_with_gains(gains));
            assert!(
                (other / plain - 1.0).abs() < 0.01,
                "{gains:?}: {plain} {other}"
            );
        }
    }

    #[test]
    fn settings_from_before_black_and_white_read_as_color() {
        let mut json = serde_json::to_value(Settings::new(est(), Adjust::default())).unwrap();
        json["estimate"].as_object_mut().unwrap().remove("film");
        json["hints"].as_object_mut().unwrap().remove("film");
        json["adjust"]["look"] = "vivid".into();
        let old: Settings = serde_json::from_value(json).unwrap();
        assert_eq!(old.estimate.film, Film::Color);
        assert_eq!(old.hints.film, None);
        assert_eq!(old.adjust.look, Look::Hard);
        assert_eq!(serde_json::to_value(Film::Bw).unwrap(), "bw");
    }

    #[test]
    fn settings_record_the_model_version() {
        let s = Settings::new(est(), Adjust::default());
        assert_eq!(s.model, MODEL_VERSION);
        let mut json = serde_json::to_value(&s).unwrap();
        json.as_object_mut().unwrap().remove("model");
        let old: Settings = serde_json::from_value(json).unwrap();
        assert_eq!(old.model, 0);
    }
}

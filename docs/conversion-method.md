# Reversal: Conversion Method

> **Working draft.** This document may change.

*Technical whitepaper · development build after engine 0.10.0 · conversion model 9 · December 2026*

Reversal converts a camera scan of a color or black and white negative into a scene-linear positive DNG. The output pixels represent light before the display tone curve. The DNG carries the tone curve in its profiles.

The [Decision Log](decision-log.md) covers the tests, alternatives and sources. The [Product Spec](spec.md) describes the controls.

## Conversion pipeline

A scan measures the light transmitted by film. Each channel is divided by the reading through clear film, then converted to optical density. For color film, the red and blue densities are mapped to the green scale using curves fitted to each frame. For black and white film, the three densities are combined into one.

Calculations use 32-bit floating point. The output is stored as 16-bit linear Rec.2020. The source file stays unchanged.

![Pipeline](images/conversion-method/01-pipeline.svg)

**Figure 1.** Shaded boxes use measurements from the frame. The first row covers decoding, measurement and color correction. The second covers the return to linear light, geometry and output. Straightening and cropping precede inversion. Mirroring and quarter turns follow it.

## Input and measurement

### Step 1. Decode the scan

LibRaw reads camera raw files and DNGs into 16-bit linear camera RGB with gamma 1. The engine requests AHD interpolation for Bayer sensors and one pass of the Markesteijn method for X-Trans. It applies no camera color matrix, automatic brightness adjustment or final white balance.

On these sensors each site records one color. To estimate the other two, a process called **demosaicing**, the decoder uses detail in neighboring channels. Reversal temporarily brings the three channels to similar levels at the film base.

First, the values for each channel are averaged within 4 × 4 blocks of the Bayer mosaic or 6 × 6 blocks of the X-Trans mosaic. Automatic detection from step 2 runs on this small image. For a base reading `T_base`, the requested channel gains are

```math
k_c = \operatorname{clamp}\!\left(\frac{T_{\text{base},G}}{T_{\text{base},c}},\ \tfrac{1}{4},\ 4\right)
```

The gains are scaled together so that the largest is 1. After interpolation, Reversal divides by the multipliers LibRaw actually applied, which can differ from the requested values on some multiple exposures. The original channel scale is restored subject to 16-bit rounding and clipping at sensor white. Samples above white can affect their neighbors in channels that clip only after interpolation. Inputs without a Bayer or X-Trans mosaic skip this balance.

The preliminary reading is always automatic. The base used for inversion is measured separately on the decoded scan and can come from a custom sample or a roll match.

### Step 2. Measure the frame

The analysis image averages 4 × 4 blocks of the decoded scan. Measurements use the straightened view. The output crop and the area used for analysis are independent.

![What the analysis looks at](images/conversion-method/02-scan-areas.svg)

**Figure 2.** The film edge or the space between frames supplies the base. The centered rectangle marks the area used to estimate film type, gray curves, exposure and black point.

#### Film base

The film base is the clear, unexposed part of the developed negative. Its linear RGB reading includes the tint of the film and the scanning light.

- **Detect.** The base is the median RGB of a patch of clear film, found automatically.
- **Custom.** A drawn sample supplies the median of each channel inside the rectangle.
- **Roll.** A match supplies a reading for each frame at its capture exposure. Gray curves and exposure remain specific to each frame.

#### Automatic base detection

The search divides the analysis image into square cells, about 150 along the long side and at least two pixels across. Cells touching clipped light or its surrounding margin (0.5% of the long side) are excluded. A pixel counts as clipped at 90% of full scale in any channel.

For each cell, brightness is the mean of the three channel medians. Among even cells, the search keeps those at least 93% as bright as the 98th percentile. It looks for the largest rectangle in the outer 15% of each side first. If that fails, it checks the whole scan for a strip spanning at least half the width or height.

| Pass | Evenness in each channel | Minimum length along an edge |
| --- | --- | --- |
| 1 | The difference between the 90th and 10th percentiles is below 5% of the median | 8% of the side |
| 2 | The means of the four quarters of the cell span less than 5% of the median | 25% |
| 3 | The same range can extend to six times the estimated noise in a quarter mean | 25% |

The first pass also checks for light through sprocket holes. If the brightest patches are too short, the search repeats at least 0.1 density below them. The lower level is accepted only if the film beside those patches confirms it.

The search stops at the first qualifying rectangle. The grain test in pass 3 requires cells at least four pixels across. It can bridge a single uneven cell between two qualifying cells at the same brightness level. The patch must be at least two cells thick. If no rectangle qualifies, the first available patch supplies an estimate. If there is no patch, the estimate uses the medians of the whole analysis image.

With at least 1,000 picture pixels outside the holder and the margin around clipped light, a second check compares the base with the 99th percentile of light in each channel. If any channel reads more than 0.05 density darker, the reading in each channel is raised to at least its own percentile and marked as an estimate. A base confirmed around sprocket holes skips this check.

#### Roll matching

Each checked reference frame contributes its local base divided by its capture exposure, calculated as shutter time × ISO / f-number². If any target lacks aperture data, the aperture term is omitted for all. If any target lacks shutter time or ISO, all exposure factors are 1.

The channel medians of the normalized readings give the shared base. When all checked readings are estimates, each channel is raised to at least the highest available normalized 99th percentile from those frames. The shared value is multiplied by each target's exposure factor. With clear film among the references, a difference above 6% in any channel from a frame's expected reading is flagged.

#### Picture area and film type

By default, the measured area spans the central 85% of each side. The holder mask starts with cells of 4 × 4 analysis pixels whose median green density exceeds 1.2. Only dense cells connected to an edge of the scan are retained. The mask grows by one cell plus 1.3% of the scan's long side. If the dense region reaches the central half of the scan, the mask is discarded. Drawing the area by hand also disables the holder mask. In either mode, pixels at or above 90% of full scale in any channel are excluded from scene analysis.

Film type is estimated from complete 4 × 4 cells in that area. The mean light in each cell is converted to density as in step 3. Cells are grouped by green density in 60 intervals of 0.05 from −1 up to, but excluding, 2. A bin needs at least 40 cells. With fewer than six populated bins the result is color.

Straight lines connect the median red and blue readings of successive bins at their median green densities. Within that range, black and white film must meet both conditions.

1. The 90th percentile of the distance from the lines in the red–blue plane is below 0.02 density.
2. The least-squares slope of red against green through the origin, fitted to the bin medians, differs from 1 by less than 0.05.

Otherwise the frame is treated as color. A manual film type overrides detection.

## From negative to positive

### Step 3. Calculate density above the base

For each channel, `T` is the linear camera signal and `T_base` is the film base reading. A floor on the ratio keeps the logarithm defined at zero.

```math
D_c = -\log_{10}\left(\max\left(T_c / T_{\text{base},c},10^{-6}\right)\right)
```

At the film base every channel reads zero density. The ratio compensates for the orange mask and cancels any linear gain common to the signal and the base in that channel. A density of 0.3 corresponds to about half the transmitted light.

![Density above base](images/conversion-method/03-density-above-base.svg)

**Figure 3. Density above the base.** The left plot shows illustrative camera signals through orange film base and through one scene pixel. In the right plot the base reads zero in every channel after normalization and conversion to density.

#### Black and white

Silver blocks the three colors about equally. Each channel contributes to a single density in proportion to the light transmitted through the base.

```math
E = \sum_c w_c D_c, \qquad w_c = \frac{T_{\text{base},c}}{\sum_k T_{\text{base},k}}
```

This density goes directly to step 6. The positive has three equal channels. The exposure anchor uses the silver density with its own offset, the black point is zero and only Exposure changes the pixels. The profile handles tone adjustments.

### Step 4. Fit the color gray curves

Each dye layer responds differently to exposure. For a neutral subject at green density `g`, a **gray curve** gives the expected red or blue density. Inverting each curve gives the green density that would produce the measured value in that channel. These are the *equivalent densities* `E_r` and `E_b`. Green keeps its own density, `E_g = D_g`. A neutral on the curves has three equal equivalent densities.

```math
D_c(g) = \text{bend}_c \cdot g^2 + \text{slope}_c \cdot g + \text{step}_c \left(1 - e^{-\min(g,0.4)/0.05}\right) \qquad 0 \le g \le \text{top}
```

The initial fit uses the following coefficients with zero step. Beyond `top` each curve continues as a straight line. [Appendix A](#appendix-a-formulas) gives the inverse and the limits on the fit.

| Channel | bend | slope |
| --- | --- | --- |
| Red | −0.0520 | 0.8481 |
| Blue | +0.1701 | 0.9823 |

The fit uses pixels above green density 0.15 and groups them into 18 bins up to 1.7. Each pass keeps pixels whose red and blue densities both lie near the current curves. The band narrows over five passes from ±0.15 through ±0.10, ±0.07 and ±0.05 to ±0.04. Each bin with at least 40 qualifying pixels contributes one median per channel, with equal weight across bins. A small penalty pulls the fit toward the starting curves.

The last two passes also fit a smooth step near the base. The step can lower the red curve or raise the blue curve by up to 0.04 density. It reaches 95% of its size by green density 0.15. The slope at the base must remain at least 0.2. The fit normally sets `top` at the 97th percentile of green density among the final near-neutral pixels.

![Gray curves](images/conversion-method/04-gray-curves.svg)

**Figure 4. Gray curves.** For a neutral, red density grows more slowly than green. Blue follows
green near the base and grows faster with density. The dashed line is green against itself.
Plotted are the starting curves, which have no step, with an illustrative `top` of 1.0.

### Step 5. Correct crosstalk

The camera channels overlap in their response to the film dyes. A fixed linear correction acts on the differences between equivalent densities.

```math
x = E_r - E_g, \qquad y = E_b - E_g
```

| New value | from x | from y |
| --- | --- | --- |
| E<sub>r</sub> − E<sub>g</sub> | 1.2493 | 0.1800 |
| E<sub>b</sub> − E<sub>g</sub> | −0.0064 | 1.6991 |
| Shift of E<sub>g</sub> | +0.1645 | −0.1247 |

Each row gives the coefficients of a weighted sum of `x` and `y`. The third row shifts green. The first and second rows give red and blue relative to that corrected green. Neutral pixels have zero differences and pass through unchanged. The resulting densities are denoted by `E′`.

### Step 6. Expand the shadows

The **toe** is the part of the film response near the base where contrast falls. The same function expands shadow differences in all channels. For color the input `u` is a corrected density `E′`. For black and white it is the silver density.

```math
\operatorname{toe}(u) = u - 0.3\, e^{-\max(u,\,-0.3)/0.35}
```

At zero density the function subtracts 0.3 density, about 1.4 stops. Below −0.3 the amount subtracted stays constant.

### Step 7. Set exposure and return to linear light

The exposure anchor `A` is halfway between the 99th percentile and the scene mean of the corrected green density before the toe, plus 0.0777. The mean excludes pixels whose original green density `D_g` is at or below 0.03. Black and white uses silver density for both statistics and for that cutoff, with an offset of 0.1027.

For each channel, the output `L_c` depends on the film gamma `γ`, the black point `k` and the slider offset `o_c` in stops.

```math
L_c = \frac{f_k\left(10^{\,(\operatorname{toe}(u_c) - A)/\gamma}\right)}{1 - k}\; 2^{\,o_c}, \qquad \gamma = 0.7, \qquad
f_k(l) = \begin{cases} l - k & l \ge 2k \\ l^2 / (4k) & l < 2k \end{cases}
```

With the sliders at zero, *frame white* is `L = 1` where the density after the toe equals the anchor. One density unit after the toe corresponds to about 4.75 stops of scene exposure.

For color, `k` is half the linear light at the 0.5th percentile of corrected green density, excluding bare film. The same black point is subtracted from all channels. Below twice that black point, a parabola meets the subtraction with the same slope and rolls off to zero. Dividing by `1 − k` preserves frame white. Exposure, Temperature and Tint apply their channel gains after this operation.

![Toe and exposure](images/conversion-method/05-toe-exposure.svg)

**Figure 5. From density to scene stops.** Output in stops from frame white against green equivalent
density, with the anchor set to an illustrative 1.0. The dashed line is the model without a toe.
Exposure, Temperature and Tint move the line up or down per channel, in stops, without changing its
slope. The figure leaves out the black point, which bends the low end of the line down to black.

### Step 8. Adjust saturation

The color channels are scaled around linear Rec.2020 luminance, with weights 0.2627, 0.6780 and 0.0593. The default saturation gain is 0.97. The slider scales it from 0 at −100 to 1.94 at +100. Negative results are clipped to zero.

Exposure spans ±3 stops. Temperature adds up to ±0.6 stops in red and the opposite in blue. Tint changes green by up to ±0.6 stops and red and blue by half as much in the opposite direction. Contrast, Highlights, Shadows, Whites and Blacks change the profiles.

## Geometry and output

### Step 9. Apply frame geometry

Straightening runs on the scan before inversion. A Catmull-Rom cubic reads a 4 × 4 neighborhood and the result is clamped to the range of the nearest 2 × 2 pixels. The straightened scan is cropped before the density calculation. Mirroring and quarter turns apply to the converted image.

### Step 10. Write the DNG

The output is a scene-linear LinearRaw DNG with three 16-bit channels in linear Rec.2020. The image is already demosaiced. The camera model is “Reversal Positive”.

![DNG layout](images/conversion-method/06-dng-layout.svg)

**Figure 6.** The first image file directory (IFD0) holds the thumbnail and file-level tags. The full image and sRGB preview are in sub-IFDs. The selected look is the main profile. Two more profiles are embedded. XMP stores the source name and the settings used for conversion. Inactive crop and film base choices stay in the app's settings files.

#### Highlight headroom

Frame white is stored at 0.2 of full scale, 2.32 stops below the top, so highlights above frame white
remain recoverable. The integer sample value is `round(clamp(L × 0.2, 0, 1) × 65535)`. BlackLevel is 0, WhiteLevel 65535, BaselineExposure 0, and
AsShotNeutral 1, 1, 1 with `crs:WhiteBalance="As Shot"`, so the white balance slider starts neutral.

![Headroom](images/conversion-method/07-headroom.svg)

**Figure 7. The 16-bit range.** Linear positive values (frame white = 1) map to stored values by a
factor of 0.2. Everything above 1.0 is headroom, up to 5.0, which a raw editor can bring back with
Highlights, Whites or Exposure. Clipping on the display is recoverable. Clipping at 5.0 in the stored
data is not.

#### Profile tone curves

Each profile carries a `ProfileToneCurve` of 1024 evenly spaced samples with endpoints (0, 0) and (1, 1). The curve maps the stored range to the display, including highlight roll-off. It applies a shoulder, a black adjustment and an S-curve in a gamma-2.2 domain, followed by the Shadows and Highlights adjustments. At Whites −100 the shoulder uses the extended Reinhard tone operator with its white point at the top of the stored range.

`DefaultBlackRender` is None for all profiles. The preview applies the selected profile's saturation and maps the values to ROMM RGB (ProPhoto) primaries for the tone curve. The result is converted to sRGB for display.

![The three looks](images/conversion-method/08-looks.svg)

**Figure 8. The three looks.** The horizontal axis shows stops relative to frame white, including 2.32 stops of headroom to its right. The vertical axis shows the gamma-2.2 encoded display value.

| Profile | S-curve slope | Display value at frame white | Additional adjustment |
| --- | ---: | ---: | --- |
| Neutral | 1.5 | 0.84 | None |
| Flat | 0.4 | 0.71 | Whites starts at −100 |
| Hard | 2.2 | 0.87 | Saturation of 1.15 in the color look table |

Black and white profiles use the same curves with saturation fixed at zero in the look table.

| Contrast | Whites |
| --- | --- |
| ![Contrast](images/conversion-method/09a-contrast.svg) | ![Whites](images/conversion-method/09b-whites.svg) |

**Figure 9. Tone sliders on Neutral.** Contrast changes the slope by a factor of up to 2.6 in either direction. Whites at −100 rolls the whole stored range off below white. At +100 it clips sooner.

#### Key DNG tags

| Element | Value |
| --- | --- |
| Photometric | LinearRaw (34892), three 16-bit integer samples |
| Color | Linear Rec.2020 through ColorMatrix1 and ForwardMatrix1 (D65) |
| Version | DNGVersion 1.4, DNGBackwardVersion 1.3 |
| Compression | Lossless JPEG in 256-pixel tiles, or uncompressed on request and for images narrower than one tile |
| Geometry | Applied to pixels, with normal orientation |
| Previews | 256-pixel thumbnail and 1024-pixel sRGB JPEG |
| Software | Engine version without the build hash |
| Scan metadata | OriginalRawFileName and available EXIF dates, exposure time, aperture, ISO and focal length |

## Appendix A. Formulas

The gray curves, exposure anchor and black point are fitted once per frame. The inverse curves and color correction apply to individual pixels. All constants here are for conversion model 9.

**Equivalent density (step 4).** With `D` the red or blue density above base and that channel's
curve `f(g) = bend·g² + slope·g + step·(1 − e^(−min(g, 0.4)/0.05))`, the equivalent green density without a
step is

```math
E = \begin{cases}
D \cdot r(\text{top}/20) & D < 0 \\
\dfrac{2D}{\text{slope} + \sqrt{\text{slope}^2 + 4\,\text{bend}\,D}} & 0 \le D \le f(\text{top}) \\
\text{top} + \big(D - f(\text{top})\big)\, r(1.9\,\text{top}) & D > f(\text{top})
\end{cases}
\qquad r(g) = \operatorname{clamp}\!\left(\frac{1}{\text{bend}\,g + \text{slope}},\ 0.6,\ 1.6\right)
```

For a curve that bends down (`bend < 0`), `top` is limited to 0.9 times its turning point,
`−slope / (2·bend)`, so the curve stays invertible. Green's equivalent density is its own density.

With a step, solve `f(E) = D` in the middle case. At `E ≥ 0.4` the step is constant. Subtract
`step·(1 − e^(−8))` from `D` and use the quadratic inverse above. Below that point the engine
uses the quadratic estimate as a starting value for bounded Newton iteration. For whole images
it tabulates the inverse over 512 equal intervals from 0 to `f(min(top, 0.4))` in channel density,
then interpolates linearly between entries.

**Gray-curve fit (step 4).** Each pass fits `bend` and `slope` for red and blue separately, by least
squares over the bin medians `(g_i, d_i)`, each weighted by `w = 0.25`, with a ridge penalty
`λ = 0.003` toward the starting curve `(bend₀, slope₀)`:

```math
\min_{\text{bend},\,\text{slope}} \sum_i w^2 \left(d_i - \text{bend}\,g_i^2 - \text{slope}\,g_i\right)^2 + \lambda\left[(\text{bend} - \text{bend}_0)^2 + (\text{slope} - \text{slope}_0)^2\right]
```

The last two passes also fit `step`, as a third term `step·(1 − e^(−min(g_i, 0.4)/0.05))` with a
penalty of 0.03 on `step²`. It is then limited to between −0.04 and 0 for red and between 0 and 0.04
for blue, and brought closer to 0 where needed, so that two values are at least 0.2: the curve's slope
at the base, `slope + step/0.05`, and `slope` itself, which it would have there without the step.
`bend` and `slope` are fitted again with the step fixed at that value. In any pass, should `slope` come
out under 0.2 without a step, it is held at 0.2, only `bend` is fitted, and there is no step. For
`0 < g < 0.4` the derivative is `slope + 2·bend·g + (step/0.05)·e^(−g/0.05)`. Beyond 0.4 the
last term drops out. The rise can fall below 0.2 away from the base. The cap on `top` keeps
the inverse on the rising part of the curve.

Bin edges are 0.15, 0.2, 0.25, 0.3, 0.35, 0.4, 0.45, 0.5, 0.55, 0.6, 0.7, 0.8, 0.9, 1.0, 1.1, 1.2,
1.3, 1.45 and 1.7. A pass with fewer than 4 bins of at least 40 pixels ends the fit, keeping the
curves of the pass before. `top` is the 97th percentile of green density over the final near-neutral
pixels if their count exceeds 200. Otherwise it is the 90th percentile over all pixels above 0.15, or 1.0 if there are none.

**Crosstalk (step 5).** With `x = E_r − E_g` and `y = E_b − E_g` from the gray curves:

```math
E_g' = E_g + 0.1645\,x - 0.1247\,y, \quad E_r' = E_g' + 1.2493\,x + 0.1800\,y, \quad E_b' = E_g' - 0.0064\,x + 1.6991\,y
```

**Exposure anchor (step 7).** Over the measured pixels, with `E_g'` before the toe:

```math
A = \tfrac12\left(P_{99}(E_g') + \operatorname{mean}_{D_g > 0.03}(E_g')\right) + 0.0777
```

For black and white, silver density `E` replaces both `E_g'` and `D_g`, and the offset is 0.1027. An empty scene mean contributes zero.

**Black point (step 7).** For color, the toe from step 6 applies to the 0.5th percentile over measured pixels with `D_g > 0.03`.

```math
k = \tfrac12 \min\left(10^{\,(\operatorname{toe}(P_{0.5}(E_g')) - A)/\gamma},\ 1\right)
```

For black and white or an empty selection above the cutoff, `k = 0`.

**Sliders (step 7).** With slider values `S` from −100 to +100, the offsets in stops are

```math
o_r = 3\tfrac{S_\text{exp}}{100} + 0.6\tfrac{S_\text{temp}}{100} + 0.3\tfrac{S_\text{tint}}{100}, \quad
o_g = 3\tfrac{S_\text{exp}}{100} - 0.6\tfrac{S_\text{tint}}{100}, \quad
o_b = 3\tfrac{S_\text{exp}}{100} - 0.6\tfrac{S_\text{temp}}{100} + 0.3\tfrac{S_\text{tint}}{100}
```

and the saturation gain is `0.97 · (1 + S_sat/100)`, applied as `Y + gain · (L − Y)` with `Y` the
Rec.2020 luminance, clipped at 0.

**Profile tone curve (step 10).** For a stored value `x` in [0, 1], with look slope `σ₀` (Neutral 1.5,
Flat 0.4, Hard 2.2), Whites `a` = (look's start + Whites slider)/100 clamped to [−1, 1] (Flat starts
at −100, the others at 0), and the other sliders divided by 100:

```math
\begin{aligned}
l &= 4x, \qquad \rho(l) = \begin{cases} l & l \le 0.2 \\ 0.2 + 0.8\left(1 - e^{-(l - 0.2)/0.8}\right) & l > 0.2 \end{cases} \\
s &= \begin{cases} \rho + |a|\left(\dfrac{l\,(1 + l/16)}{1 + l} - \rho\right) & a < 0 \\ \rho\,(1 + a\,\rho) & a \ge 0 \end{cases} \\
p &= \frac{\operatorname{clamp}(s, 0, 1)^{1/2.2} - k}{1 - k}, \qquad k = -0.12\,S_\text{blacks} \\
q &= \tfrac12\left(1 + \frac{\tanh\big(\sigma\,(p - \tfrac12)\big)}{\tanh(\sigma/2)}\right), \qquad \sigma = \sigma_0 \cdot 2.6^{S_\text{contrast}} \\
q' &= q + 0.9\,S_\text{shadows}\, q(1-q)^2 + 0.9\,S_\text{highlights}\, q^2(1-q) \\
y &= \operatorname{clamp}(q', 0, 1)^{2.2}
\end{aligned}
```

`p` and `q` are clamped to [0, 1], and the first and last of the 1024 samples are pinned to (0, 0)
and (1, 1). The local variable `k` here describes the Blacks slider, separate from the frame black point in step 7.

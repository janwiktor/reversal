# Reversal: Decision Log

> **Working draft.** This document may change.

This log records the choices behind Reversal and the tests from November and December 2026. The tables include earlier versions and alternatives that were dropped. The [Conversion Method](conversion-method.md) gives the current formulas and constants. The [Product Spec](spec.md) covers the controls and their behavior.

- [Test sets and scoring](#test-sets-and-scoring)
- [Input and measurement](#input-and-measurement)
- [Color and exposure](#color-and-exposure)
- [DNG and raw editors](#dng-and-raw-editors)
- [Implementation and distribution](#implementation-and-distribution)
- [Sources](#sources)

## Test sets and scoring

### Test sets and reference conversions

Each test uses a selection of frames, so the counts vary across studies.

- **Main set.** The author's own library of scans. The author holds publication rights and uses this set for all photographic examples in the documentation.
- **Online set.** Files shared with the author online. The author is not authorized to publish or redistribute these files or their conversions. Only measurements and observations from this set appear here.

An **ad hoc test** uses material selected for a specific question. For example, the decoder test
reconstructs a sensor mosaic from an image with known pixel values.

A **reference conversion** is a positive of the same negative, manually curated by the author
in photo editing software (the **reference software**). For the comparisons below, the author
adjusted the Main set conversions by hand and used the reference software's standard settings
for the Online set. A lower error means closer agreement with that rendering. It cannot establish
the original colors of the scene.

### Which frames were scored?

| Study | Main set | Online set |
| --- | --- | --- |
| [Models 7 and 8](model-7-and-8.md) | 22 color frames from 6 rolls scanned with a Nikon D5100 | 49 color frames from 26 other cameras |
| [Models 8 and 9](model-8-and-9.md) | The same 22 frames plus one more from that camera | The same 49 frames |

Of the original 22 Main set frames, 14 were used to fit the model. The other eight came from two harder rolls of four frames each, showing forest and metro scenes. These are the Main set frames in the earlier tests unless
a test specifies a different sample. An ad hoc check compares four chart frames from two cameras
with the chart's published colors.

### How to read the scores

The tests align each rendering with its reference conversion and compare them in CIELAB.
L\* measures lightness. The a\* axis runs from green to red and b\* from blue to yellow.
Chroma is the distance from gray in that plane. Hue is the angle around gray.

- **Original tests.** Render to 8-bit sRGB with a fixed preview curve, convert to CIELAB under D65 daylight and count pixels between L\* 12 and 92 on film denser than 0.03 above the base.
- **Model 9 comparison.** Check the picture areas by eye, average 4 × 4 blocks in linear light and keep blocks with reference L\* above 5 and below 97.

Changing which pixels count changes the score even for the same model. Compare results within
each study against its own baseline.

| Score | How it is computed | Scale and extremes |
| --- | --- | --- |
| **Color error** | Distance between the Reversal and reference conversions in the a\*b\* plane, averaged over a frame's pixels, then over frames. Lightness is left out. | 0 means every pixel has the reference's color. Two saturated opposite colors can differ by over 100. For scale, a full CIELAB difference (ΔE\*ab, lightness included) of about 2.3 is just noticeable side by side (Mahy et al., 1994). An early baseline scored 7.55. |
| **Brightness error** | Root mean square of the L\* difference. | L\* runs from 0 (black) to 100 (white). 0 means identical lightness everywhere. A score of 100 would be black against white. The same baseline scored 8.67. |
| **Neutral cast** | Over pixels the reference shows as near-neutral (chroma below 7, L\* above 18): the length of the average a\*b\* difference. Frames with 100 or fewer such pixels are left out. | 0 means grays carry no tint on average, relative to the reference. Opposing errors can cancel out. The same baseline scored 3.82. |
| **Hue drift** | Angle between the hue of the conversion and of the reference, in the a\*b\* plane, over pixels of one hue family (blues, greens or warm tones). | 0° is the same hue, 180° the opposite hue. |
| **Chroma ratio** | Mean chroma of the conversion divided by that of the reference. | 1 means equally saturated on average. Above 1 is more saturated. |
| **Frames better / worse** | Count of frames whose color error falls or rises, applying a threshold where specified. | Each test gives its sample size. |

Some results are in density, the negative base-10 logarithm of relative transmission. A density
difference of 0.3 halves the light, one stop. In the positive, a density error in the exposure
anchor (step 7) of 0.1 moves the picture by about half a stop.

Unless a test says otherwise, the early scores predate the change to [film base detection](#film-base). The first 14 frames served both for fitting and for scoring. The two harder rolls influenced the choice of search method and exposure mix. Scores on those frames can overstate the improvement on new rolls.

## Input and measurement

### Raw decoder

LibRaw reads camera raw files and DNGs directly. A separate raw-to-DNG step would add another file without changing the inversion. The apps build LibRaw without OpenMP, lcms or libjpeg. On three test files this produced identical DNGs, at the cost of support for input DNGs with lossy JPEG compression.

<details>
<summary>Decoder options and format support</summary>

| Option | Pros | Cons | Outcome |
| --- | --- | --- | --- |
| [LibRaw](https://www.libraw.org/), [LGPL 2.1 or CDDL 1.0](https://third-party-mirror.googlesource.com/libraw/+/refs/heads/master/LICENSE) | Reads 1,000+ cameras and DNG. Gives levels and matrices | New cameras need LibRaw updates | Chosen, under the CDDL in every build. See [License](#license) |
| [Adobe DNG SDK](https://www.adobe.com/si/support/downloads/dng/dng_sdk.html), 1.7.1 build 2611 | Every DNG feature, including JPEG XL | Reads DNG only. Terms [not stated on the download page](https://community.adobe.com/questions-563/adobe-dng-sdk-terms-of-use-licensing-182173) | Rejected |
| [Adobe DNG Converter](https://www.adobe.com/si/support/downloads/dng/dng_sdk.html) | Adobe's camera coverage, with a command line | Separate install, macOS and Windows only | Fallback for users with unsupported cameras |
| Convert in a raw editor first | No decoder needed in Reversal | Extra manual step | Rejected |
| rawler from [DNGLab](https://github.com/dnglab/dnglab) | Pure Rust, LGPL-2.1 | Self-described alpha, unstable API, may panic on bad input | Rejected |

</details>

### Channel balance before demosaicing

The decoder temporarily balances the channels so that clear film reads gray during interpolation. In an early test on eight scans of one stock, fine color noise fell 6.9% but fine brightness detail fell 3.2%. The crops looked much the same. Those scans included no X-Trans files, and the test could not distinguish real detail from interpolation errors.

A second test used images with known RGB values to measure reconstruction error. Median color error fell 26% on Bayer and 56% on X-Trans. Camera white balance helped less. Estimating the film base from blocks of the mosaic avoided a second full decode. Against reference conversions, color error rose slightly with this change alone, from 5.29 to 5.34 on the Main set and from 8.00 to 8.02 on the Online set.

<details>
<summary>Reconstruction, rounding and timing on 131 scans</summary>

This ad hoc test used 94 Bayer color scans, 18 X-Trans color scans, 16 black and white scans and 3 scans of misprocessed film. The last three were excluded from the medians.

Averaging each channel over whole blocks of the mosaic (4 × 4 for Bayer, 6 × 6 for X-Trans) gave a small image with known RGB values. Sampling that image through the mosaic again made it possible to measure the reconstruction error in L\*a\*b\* before clipping to sRGB. The image is unusually sharp per pixel, so the percentages can overstate the improvement on a real scan. Fine detail is the difference from a 9 × 9 local mean. Changes are medians relative to decoding without channel balance.

| Tested | Effect | Decision |
| --- | --- | --- |
| Balance to the film base, known RGB values | Error in color down 26% on Bayer and 56% on X-Trans, no scan worse. In brightness down 19% and 42%, with 4 of 94 Bayer scans worse, by 3–11%, and down 26% on black and white. With shot and read noise added, 25% and 53%, and 18% and 34% | Adopt |
| Fine brightness detail, known RGB values | Without balance it's too strong on 74 of 94 Bayer scans, and off by 4.5%. With it, off by 1.4%, though farther off than before on 16. X-Trans is off by 1.1% either way | Most of what the first test counted as lost detail was false |
| The camera's own white balance instead | Error in color down 24% and 37%, in brightness 24% and 37%, but true fine detail about 4% weaker, and color up to 15% worse on 2 scans | Reject |
| The picture's median gray instead, in an earlier reconstruction test | Behind the film base, with 25 Bayer scans worse in brightness | Reject |
| Finding the base: from a first full decode, or from the mosaic averaged over blocks | The gains from the mosaic differ by 0.09% (median) and 0.9% (90th percentile). Two scans differ by more than 5%. On one of them the decode had taken bare light for film base, and the mosaic's reading matches the rest of the roll. On 81 more scans, 0.06% and 0.5% | The mosaic, which adds about a seventh to a decode, where decoding twice doubles it |
| Gains that are off, on 12 scans | At 10% and 25% off, almost as good as exact ones. At 60%, error in color still down 14% on Bayer and 45% on X-Trans. The wrong way round, up 57% and 120%. At 4 on red and 1/4 on blue, 2.7 times the error | Limit them to 1/4–4. The scans need 0.6–3.3 |
| Balanced decode on real scans | Fine color down 9% on Bayer and 36% on X-Trans, no scan worse. Fine brightness down 3% and up 2%, and down 5% on black and white. Color error 5.29 and 5.34 on 23 Main set frames, 8.00 and 8.02 on 49 Online set frames. The same film type on all 131 | Adopt |
| Previews, before and after | 10 of 131 move by more than 1 ΔE2000, the most by 10, where the bare light above is no longer taken for film base, and by 3.4 otherwise. On all 10 the base detection settled on another patch of film, though the scan had hardly changed | Retain the separate base measurement on the decoded scan |
| Samples above the sensor's white | 43 of 131 scans have them, by up to 3.4%, in light that no film held back. On 13 it's in a channel that the balance scales down, where they're cut to white after the demosaic instead of before, and can brighten the pixels beside them. Those with a darker neighbor are 0.03% of a scan's pixels at most | Accept. LibRaw offers no way to cut them first |
| Synthetic Nikon multiple exposure | LibRaw takes it as white balanced and divides the gains by the camera's white balance. Before the balance, that clipped a green of 0.5 to white | Undo the actual multipliers to restore the recorded levels |
| Time | With the apps' LibRaw, a decode from 1.26 to 1.44 s at 61 megapixels and from 0.47 to 0.53 s at 16. A whole conversion of the larger one takes 2.6 s in place of 2.4 s. Its peak memory is the same on Bayer and 9% higher on X-Trans | Accept |

On clear film the gains needed to match green ranged from 0.6 to 2.2 for red and 1.0 to 3.3 for blue. After scaling and rounding to 16 bits, adjacent levels were up to 4.4 units apart on a scale of 65,535, roughly one step of a 14-bit sensor. At the allowed gain limits the spacing can reach 16 units.

A separate comparison of 38 Main set color frames measured the distance between models 8 and 9 directly, without reference conversions. The median distance in a\*b\* was 0.49, with 9 frames over 1. Two of those 9 had no step in either curve. In both, the base reading moved to another patch after the decoder change. [Models 8 and 9 Compared](model-8-and-9.md) gives the method and examples.

</details>

### Film base

The largest even patch of clear film gives a more reliable base than the brightest pixels, which can include light through sprocket holes. The search covers both the edge and strips across the scan. A fixed 7% brightness range excludes patches that drift into the picture.

On a scan cropped to the picture, detection can mistake a patch of the scene for clear film. The 99th percentile of transmitted light in each channel sets a lower bound, with a margin of 0.05 density. On 17 tight crops, median ΔE fell from 8.2 to 5.9. Using the brightest picture areas as the sole base failed on frames without deep shadows.

<details>
<summary>Patch selection on 25 frames and follow-up checks on 224 and 233 scans</summary>

Tested on 25 frames, comparing base values rather than finished images. The Main set comparisons use reference conversions.

| Tested | Effect | Decision |
| --- | --- | --- |
| Largest even patch, against the median of the brightest 3% of pixels | The old method drew a strip through holes and markings, and landed on picture content when no edge showed. The green base moved +0.1% to −6.2% (median about −1.6%). Red to green −0.3% to +1.2%, blue to green −1.3% to +0.9% | Adopted after review by eye |
| Reporting frames with no clear film | 5 of 25 reported: 4 barely show a film edge, 1 is a real miss. 1 further frame counted as found from a thin sliver that may not be clear film | Warn instead of marking an unwanted area |
| Sprocket holes and grain on 224 scans | 126 scans had no detected base. On 40, light through holes was about 45% brighter in green than the film. On grainy edges, variation within a cell was 6–10%, against 2–4% on clear edges | Skip short bright patches separated by 0.1 density from the surrounding clear film. If the pixel test fails, compare the means of each cell's quarters |
| Handling unclipped sprocket holes together with a second pass using cell quarters | Together these changes improved detection from 98 to 216 of the 224 frames. The original 98 readings were unchanged. Requiring a patch to span a quarter of a side eliminated two false readings at the cost of one short edge | Adopt in model 4 |
| Coarse grain on 233 scans | Five frames of one roll failed both passes. Cell quarters differed by 3–8% and illumination fell 15% across the scan. A grain-dependent tolerance recovered all five bases within 1% of each other and preserved the 220 earlier readings | Run a third pass. Allow six times the estimated noise in the quarter means, with grain capped at 8% of the level. Bridge isolated gaps and require a patch two cells thick |
| Replacing the second pass with the grain test | Smooth picture areas passed and two frames were lost. The grain pass alone missed 44 frames | Keep the three passes in order |
| Restrict the edge search to the 7.5% outside the default area | One frame gained and one lost. Nine readings moved by 2–4%. Setting brightness from the narrow band alone included holes on two scans, 81% and 106% too high | Keep the 15% band |
| Remove the search across the scan | Three frames lost their only clear film in a gap between pictures. Square pictures in 3:2 scans can also have film edges inside the measured area | Keep the cross-scan search |
| Allow brightness to drift along a patch, on 233 scans and their central 60% and 75% crops | One frame lost and 58 readings 3–12% darker. As an extra pass with 1.5% steps and a 20% floor, two frames gained but sky and snow passed on 11 more of the 60% crops. With 0.5% steps and a 12% floor, one frame gained and picture areas still passed | Reject. Judge a patch against one level |
| Widen the brightness range from 7% to 10% | One unevenly lit frame gained, 58 readings 4–7% darker. In an earlier test, the base fell by up to 7.6% on frames that already read well | Keep 7% |

</details>

<details>
<summary>Comparison with earlier detection, missing borders and the lower bound</summary>

| Tested | Effect | Decision |
| --- | --- | --- |
| Current detection on the Main set, against the old one, with the 85% measured area | Color error 7.55 against 7.63, brightness error 8.67 against 8.69, neutral cast 3.82 against 3.77. The old scores came from earlier scripts, so this is close rather than exact | No score penalty. Keep |
| Use each channel's 99.5th percentile of light as the base, with exposure and saturation refitted | Under Neutral, color error, brightness error and neutral cast were 6.82, 7.59 and 2.97 with film edges, against 6.91, 7.61 and 3.34 for the measured base. Without edges the scores were 7.11, 7.48 and 3.01. One frame's color error rose by 6.6 | Retain a separate measurement of clear film |
| Simulate pictures without deep shadows by excluding densities below 0.1, 0.2 or 0.3 above the base | With the same percentile as a substitute for the base, color error rose to 9.27, 11.83 and 15.52, against 6.91, 6.78 and 6.65. With straight lines in place of gray curves on whole frames, color error reached 9.9–10.4 and neutral cast 7.8–8.6 | The brightest part of a picture need not be clear film |
| Bound the base by the 99th percentile of light with a 0.05 density margin, excluding holder and near-clipped areas | No Main set reading changed. Using the 99.9th percentile raised two bases by 0.17–0.21 and cost one frame 9.3 in color error. Without the margin, nine bases rose by 0.01–0.03 and one frame lost 1.8 | Use the 99th percentile and retain the margin |
| Same lower bound on 63 Online set files from 29 cameras in 8 formats | Mean ΔE against standard reference conversions fell from 20.6 to 19.3 and median ΔE from 16.3 to 15.3. Five frames improved by 1.2–25.7 and one in a window mount worsened by 2.4 | Mark readings raised by the bound as estimates |
| Four ColorChecker frames and 17 picture-only crops | Chart errors on the two affected frames fell from 15.6 and 21.8 to 14.7 and 13.4. On tight crops, mean ΔE against the same crops converted with the full scan's base fell from 12.2 to 6.0 and the worst from 45.5 to 15.6 | With no deep shadows, green could still be 0.6 density too dark. Use another frame from the roll when possible |
| Ad hoc check on 189 local scans | Only one changed, a black and white negative without clear film. Applying the bound beside unclipped sprocket holes had raised readings on a whole roll by 0.29 | Exempt a base confirmed by even film surrounding the holes |

</details>

### Sharing a base across a roll

Matching is optional. Only the base is shared. Sharing gray curves as well increased color error. Normalizing the base readings for capture exposure before taking the median reduced the spread on six rolls from 15–133% to 0.2–16%. A change of light or an unrecorded aperture can still throw off the match.

If no reference frame shows clear film, the brightest reliable reading in each channel across the references sets a lower bound. On 53 tight crops, 3 readings were more than 0.1 density off in green, down from 10. The worst roll was still 0.22 too dark.

<details>
<summary>Matching, exposure differences and missing clear film</summary>

| Tested | Effect | Decision |
| --- | --- | --- |
| Shared base, against each frame's own, on rolls of 8, 4 and 2 scored frames | Color error from 6.41 to 6.38, 6.43 to 6.23, and 14.48 to 12.62. On the last, neutral cast rose from 2.59 to 7.5 | Opt-in, never automatic |
| Sharing gray curves as well | Color error rose to 7.89 and 6.92 on the first two rolls, and 12.71 on the last | Share the base only |
| Spread of readings on nine similar frames | Green readings ranged from 0.381 to 0.392. The grouping was inferred from sequence numbers | Flag differences above 6%. The threshold was not independently validated |
| Normalize by shutter time × ISO / f-number² on 54 frames with clear film from 11 rolls (9 local and 2 Online set) | Six rolls had exposure changes. The greatest spread in any channel fell from 15–133% to 0.2–16%. Two outliers differed in color and were excluded from the figures. Rolls at constant exposure were unchanged | Normalize before the median and restore each frame's exposure afterward. Omit aperture if any is missing. Use one level if any shutter time or ISO is absent |
| Six Online set frames from one roll, against reference conversions | With shutter times from 1/50 to 1/30 s, the spread in readings fell from 71% to 7.4%. A single level cost three frames 1.3–3.5 ΔE. After normalization all six were within 0.4 of their individual bases | Use the exposure-adjusted match |
| One misread reference in a group of three Online set frames | The other two frames were 5 and 23 ΔE worse than with individual readings, against 46 and 42 worse at a single level | Flag frames without clear film when a clear reading sets the match |
| Highest normalized 99th percentile in each channel when no reference shows clear film, on 53 tight crops from 11 rolls | Mean green error fell from 0.056 to 0.026 and the worst from 0.38 to 0.22. Worst color error in density fell from 0.11 to 0.06. The 99.9th percentile raised one roll by 0.47 in green and 0.25 in color | Use the 99th percentile only when every reference is an estimate |

</details>

### Compatibility of saved matches

A match depends on how the decoder reconstructs RGB. Reversal records the measurement inputs and tracks compatibility separately from the conversion model. When an older reading is incompatible, the roll needs a new measurement or a reset. Crop and Develop settings are independent.

On a synthetic Nikon multiple exposure, a match from model 8 gave a neutral patch linear RGB (0.0375, 0.1559, 0.0575) after the change. Measuring the same base again gave (0.1210, 0.1195, 0.1202). Changing the gray curves alone did not produce that cast.

### Measured area and holder

Measuring the whole scan can put the white point on the opaque holder. The default covers the central 85% of each side and excludes dense regions connected to the scan edge. A tighter rectangle alone cut too far into pictures that filled the scan. Rejecting every dense pixel removed highlights inside the picture.

A translucent holder or one that stops short of the scan edge can escape the mask. A dense region of the picture touching the edge can be excluded by mistake. A hand-drawn area replaces the mask. Strips with several pictures need a separate measured area and crop for each picture.

<details>
<summary>Area, density threshold and mask size</summary>

| Tested | Effect | Decision |
| --- | --- | --- |
| Whole scan | A black holder edge landed on the white point | Reject |
| Early frame and holder detectors on the Main set | Holder detection reached color error 7.79 and brightness error 8.79, no better than a centered rectangle | Drop both prototypes. The edge-connected mask was tested separately below |
| Centered area from 95% to 70% | Color error from 7.83 to 7.47. Brightness error 11.09 at 95%, where the area takes in holders, falling to 8.48 at 80% and 8.59 at 70%. At 85%: 7.63 and 8.69, with the lowest neutral cast, 3.77 | 85%, adjustable, with drawing by hand as the fallback |

On the Main set, the centered 85% already cleared the holder. A second camera, with square frames inside a 3:2 scan, keeps the holder inside any area wide enough to hold the frame. Blocked light reads near black in the scan, so it took the white point: 7 of 12 frames opened far too dark, with exposure anchors of 1.45–1.87 against 0.58–0.97 at a 55% area. Those 12 frames have no reference conversions, so 55% is a comparison and not a target.

| Tested | Effect | Decision |
| --- | --- | --- |
| Tighter area on the second camera | Every frame settled by 55%. At 60%, 3 frames were still off | Too tight a default for frames that fill their scan |
| Dense cells connected to the scan's edge, against every dense pixel | Exposure gap from the 55% result: from a mean of 0.45 and a worst of 1.02 to a mean of about 0.05 and a worst of 0.13. A plain density limit behaved about the same on these frames, but also takes dense picture inside the frame | Connected to the edge |
| Density limit of 1.0, 1.2, 1.4 and 1.6 | 1.0 took real picture on 2 frames, growing the mask from 6.6% to 15.9% and from 0% to 7.8% of the scan. 1.6 left the anchor 0.22 off on 1 frame | 1.2 |
| Margin around the holder, from 0 to 80 analysis pixels | Without one, the holder's soft edge misled the gray fit: 18.7 ΔE from the 55% result on 1 frame and 3.9 on another. At 10 to 40 pixels, about 0.6 and 1.0–1.5 | 20 on a 1,508-pixel side, as a share of the long side |
| Masks on 44 frames, judged by eye at contact-sheet size, with no hand-labeled pixels | No holder missed and no main picture taken. 3 frames lost up to 0.2% of the scan on a neighboring frame at the edge, with no change in exposure. No mask reached the central 50% | Use by default. If dense cells reach the center, they aren't treated as holder |
| Reference frames at each area, without and with the mask | At 85%, color error, brightness error and neutral cast didn't change (7.55, 8.67, 3.82). At 100%, 8.86, 16.80, 3.59 became 7.75, 8.76, 4.08. At 95%, 7.71, 10.92, 3.89 became 7.73, 8.81, 4.02 | Keep 85% as the default |

The thresholds were chosen on these frames. All the holders tested were opaque.

</details>

### Black and white negatives

The spread of colors around the frame's gray curve and the slope of red against green together classified all 220 test scans correctly. Base color alone varied too much with the light. The thresholds were selected on the same scans, with no separate validation set.

A silver image needs one density. A channel that receives more light through the base has less relative shot noise, so it gets more weight. The color correction and saturation stages are skipped. The shared toe and exposure calculation still apply.

<details>
<summary>Film type detection and visual checks</summary>

Film type detection was tested on 220 scans: 160 black and white and 60 color, from a Nikon D5100 and a Fujifilm camera. Color includes several stocks, CineStill 400D, and a misprocessed roll with weak color. Every frame's type was confirmed by eye where the base color didn't settle it. The scores below are on the measured area, as density above base.

| Tested | Effect | Decision |
| --- | --- | --- |
| Base color, red against blue | On one light, black and white 0.62–0.72 and color 1.14–2.16. It depends on the light and white balance, and misread a color frame whose base detection landed on bare light | Reject |
| Spread around the frame's own gray curve, per analysis pixel (90th percentile) | Black and white reached 0.027 from grain and noise, color started at 0.025 | Reject: they overlap |
| The same on cells of 4 by 4 analysis pixels | Black and white 0.004–0.011, color 0.0197–0.18. The lowest color frames are near-gray scenes | Keep, below 0.02 |
| Slope of red against green density along that curve | Black and white 1.000–1.024 on both cameras, color 0.67–0.93, also on the near-gray scenes | Keep, within 0.05 of 1 |
| Both together | All 220 frames right. Spread alone would have taken a near-gray color frame, at 0.0197, for black and white | Adopt |
| Density bins from the base up, as for the gray curves | A black and white frame filling the scan, with no clear film, had its base guessed from the picture, so half its cells sat below it, and too few bins remained to tell | Bins reach 1.0 below the base: on black and white a guessed base moves every channel alike |

A frame needs 6 filled density bins, or it stays color.

There are no black and white reference conversions, so the conversion was checked by eye on 6 frames from 6 rolls and two cameras, including Ilford HP5 Plus and FP4 Plus. In Apple's raw engine, the DNG opened gray and matched the app's preview.

For color, DNG pixels stayed byte-identical on two files, one from each camera.

</details>

## Color and exposure

### Density above the film base

Dividing each channel by its clear-film reading removes the tint of the film base and cancels any linear gain shared by both readings. At each wavelength the densities of overlapping dyes add. Broad camera channels approximate that relationship. This gives a way to correct dye overlap and differences in contrast between layers that a simple reversal of brightness, a lookup table or a power per channel does not provide on its own.

Density here follows the camera's own spectral response. Measuring Status M or printing density would require a separate transform for each camera. Controls modeled on enlarger heads and lab scanners added nothing in the initial trial, so the app uses familiar photographic adjustments.

### Gray curves for each frame

Each frame gets one red curve and one blue curve against green density. Each curve passes through the base and has one bend. A second bend, a free offset at the base and a common curve for a whole roll increased error. Green was usually the least noisy channel.

The search for neutrals narrows over five passes and gives each populated density bin equal weight. A weak pull toward the starting curves reduced color error from 8.26 to 8.10. A fixed 50% blend raised it to 9.18. Filtering out sky or foliage sometimes removed the very pixels needed for a reliable fit. A frame with few neutrals or a misread base can still have a strong cast.

<details>
<summary>Curve shape, neutral selection and color controls</summary>

| Tested | Effect | Decision |
| --- | --- | --- |
| Per-frame gray curves, against per-channel black and white points | Color error from 10.3 to 7.7 on the original frames, 11.2–18.1 to 8.0 on forest and 13.9–16.0 to 8.0 on metro. Brightness error from 19.8 to 8.8, 17.7–57.7 to 6.7 and 22.7–39.0 to 10.7. Ranges run from a hand-set area to the area as shipped. A prototype with looser alignment and a slightly different mask reached color error 7.7–8.8 | Adopt |
| Curve shape | Color error 8.26 with one bend, 8.81 with two, 8.90 free form | One bend |
| Where the curve is anchored | Color error about 8 through the film base. Anchored on highlights, 16–18, because blue skies aren't neutral. With a free offset from the base, worse on every group, at 15.2 on metro | Through the base |
| Search band for neutral pixels | Narrowing it with equal bins took color error from 14.9 to 9.4 on forest, and from 20.9 to 9.8 on its worst frame | Keep |
| Light pull toward an averaged curve | Color error from 8.26 to 8.10. A fixed 50% blend made it worse, at 9.18 | Keep the light pull |
| One curve per roll, against one per frame | Color error from about 8 to 8.8–12.5 | One per frame |
| RGB or CMY sliders, using the best possible per-frame offsets | Warm hues still drifted 21° | No such controls |

</details>

<details>
<summary>Alternatives for frames with few neutrals</summary>

Tested on the Main set with the current film base detection, where the search used as a baseline scored color error 7.55 and neutral cast 3.82.

| Tested | Effect | Decision |
| --- | --- | --- |
| Stronger pull toward the averaged curve | Color error 7.64 at the lightest step, double the original pull, and 11.42 on the averaged curve alone. Choosing the best pull or blend for each frame with hindsight reaches only 7.07 | Keep the original pull |
| Pull set per frame by how much gray evidence the frame has | Color error 7.73 on rolls held out of choosing the rule, though the best rule reached 7.42 on the frames it was chosen from. Pixel counts, density coverage and spread around the curve predict poorly which frames benefit | Reject |
| Pull toward a curve pooled from the roll, with and without the current frame | At five times the original strength, color error fell from 7.34 to 7.19–7.21 but neutral cast rose from 3.77 to 3.81–3.84. Two frames accounted for the gain. Excluding their roll increased color error by 0.01–0.03 | Reject. The five roll groupings were inferred from file sequences |
| Choose both pooling and strength using separate rolls for evaluation | Color error was 7.34, level with the original method. Weighting by evidence of gray gave 7.47–8.03, and using the pooled curve alone gave 8.82 | Keep the common starting curves |
| Leaving foliage hues out of the search | Color error 7.57–7.81 and neutral cast 4.19–4.60 at settings that change results, with a loose setting matching 7.55. Foliage turned teal on two forest frames, where color error rose by up to 6.4, because foliage is much of what the fit has to work with | Reject |
| Leaving sky hues out of the search | Color error 7.66–7.97 at settings that change results. On one forest frame it rose from 7.86 to 17.28 | Reject |
| Leaving foliage out, unless that removes over 15% of a pass's candidate pixels | Color error 7.38 and neutral cast 3.76, with 11 frames better and 3 worse. The guard was chosen after seeing the failures, and nearby settings give 7.33–7.55. One frame gives almost 40% of the gain. On 10 color frames with no reference conversion the average change was 0.53 ΔE, and at most 1.27. Crops looked much the same at contact-sheet size | Don't adopt: too small and too tuned to justify two constants and a hue rule |
| Measure along mean density, or weight densities by transmitted light | Color error 7.62–7.71 and neutral cast 3.92–4.00. Brightness error was 8.68 with tone from green and 8.78–8.96 with tone from the new axis, against 8.67. On 43 frames from two cameras most changes were below 1 ΔE with no consistent visual improvement | Keep green |

</details>

### Shadow color near the base

Model 9 allows a small step down in red and up in blue in the last two passes of the fit. A step in either direction disturbed other frames. A minimum slope of 0.2 keeps the red curve invertible and limits the increase in shadow grain. A table of inverse values per frame reduced the extra time for a 61-megapixel conversion from about 50% to 5%.

With the previous decoder, this change took color error from 8.44 to 8.00 on the Online set and from 5.24 to 5.29 on the Main set. Most of the gain came from one roll. The direction and limits were chosen after seeing those frames. [Models 8 and 9 Compared](model-8-and-9.md) also measures the combined effect of the step and decoder changes.

<details>
<summary>Direction, width, minimum slope and grain</summary>

On one roll of Ektar 100 in the Online set, shadows came out cyan. Neutral shadows there miss the fitted curve by 0.03–0.04 right beside the film base, red low and blue high, where one bend through the base can't follow. The other rolls show almost none of it on average. The fix tested is a step in each curve, `step · (1 − e^(−g/0.05))`, which is nearly complete at 0.15, where the fit's first bin starts. It differs from the free offset rejected earlier: the curve still goes through the base, and the step has a limit.

Unless stated otherwise, Reversal converted each frame at automatic settings. This comparison used 23 Main set frames (the previous 22 plus one) and the same 49 Online set frames. The scoring area was checked by eye for each picture and differs from the earlier tests. Model 8 scored 5.24 on the Main set and 8.44 on the Online set.

| Tested | Effect | Decision |
| --- | --- | --- |
| Step in either direction, in hand-drawn areas | 6.34 on the Main set against 5.34, with 18 of 23 worse, and 7.98 on the Online set against 8.47 | Reject |
| One way per layer, red down and blue up, at most 0.04 | 5.28 and 7.84. On a scan made with light filtered against the orange mask, color error rose from 11.4 to 18.6: fitted from the first round, the step changed which pixels counted as gray | Keep the direction and the limit |
| The same, fitted only in the last two of the five search rounds | 5.29 and 7.87, and that scan back at 11.3. In the last three rounds or the last one alone, about the same | Adopt |
| Visual comparison with model 8 before adding the minimum slope, on the 60 of 112 frames that visibly changed | 27 preferred with the step, 4 without, 29 no preference. Among the 20 without reference conversions, 12, 2 and 6 | Retain the directional step |
| Slope of the red curve at the base, on 131 frames | It fell below 0 on 7 of them, so it had no inverse there. On the worst, the deepest shadows broke into speckles at full size, with 43% more grain in a\*, and 29% more on another | Require a slope at the base |
| Least slope at the base of 0.1, 0.2 and 0.3, against none | 7.96, 8.00 and 8.05 against 7.87. Grain on the two frames above up by 10% and 23%, 5% and 15%, 1% and 8%. In the two worst spots on the first, fine red–green detail is up by 44–48%, 30–33% and 17–19%, against 88–108% without a least slope: much weaker, not gone | Adopt 0.2. It visibly moves 8 of the 112 frames from what was judged, all toward model 8 |
| Wider steps, complete at 0.2–0.3 instead of 0.15, with limits of 0.04–0.06 and the slope at 0.2 or 0.3 | 8.01–8.07 in drawn areas, against 8.06 | Keep 0.15. The score was more sensitive to the minimum slope |
| Four frames of a color chart, in drawn areas | Mean color error 10.02 and 10.05. Tint of the gray patches from 5.67 to 5.40 | No harm to colors outside the shadows |

With the final gray curves and the previous decoder, color error is 5.29 on the Main set and 8.00 on the Online set. On the Online set 13 frames are better by more than 0.5 and 4 worse, the worst by 1.3. The Ektar roll goes from 13.03 to 10.92 and the other 43 frames from 7.81 to 7.59. One Main set frame gets worse by 2.5, where a dark wall turns olive, and was still preferred by eye.

In that trial with the previous decoder, 38 of 112 frames needed no step. In 49 frames at least one layer had a step of 0.02 or more. Some thin frames retained a blue or purple shadow cast.

</details>

### Crosstalk from overlapping dye responses

The correction acts on differences in density so it leaves neutrals alone. The first fit reduced hue drift in blues and warm colors but increased it in greens. A prediction from the spectra of the light, sensor and dyes pointed in a similar direction at about 2.9 times the strength. It depended heavily on the assumed light source. With the best estimate of the light, color error was 7.88, against 7.55 for the fit and 7.76 with no correction.

<details>
<summary>Spectral predictions and the first fit</summary>

A forward model of the scan can predict the crosstalk correction instead of fitting it: integrate light, [sensor](https://www.gujinwei.org/research/camspec/db.html) and dye spectra to get how each dye reaches each channel, then invert that. Inputs were the measured D5100 curves, dye curves read from a published plot based on the [VISION3 50D datasheet](https://www.kodak.com/content/products-brochures/Film/VISION3_50D_5203_TI-2657_Technical-Data_EN.pdf), and a film mask fitted to the measured base colors. The scans used a CineStill CS-Lite (stated CRI 95+). Its spectrum isn't published, so the lights below are estimates.

Tested on the Main set with the current film base detection, where the fitted correction scores color error 7.55 and neutral cast 3.82. Saturation was set so each variant has the same overall chroma, because the model is about 2.9× as strong as the fitted correction and would otherwise score mostly as oversaturation. Hue errors use their own hue bins, on colored pixels only: warm, green and blue are 16.6°, 14.8° and 19.1° for the fitted correction, so they don't compare with the hue drift above.

| Tested | Effect | Decision |
| --- | --- | --- |
| Density crosstalk correction | Hue drift from 18–21° to 7–12° on blues, and from 5–10° to 2–7° on warm tones. Greens drift about 7–10° further | Keep the correction and test the fit across cameras |
| Predicted correction, for the estimated lights | Color error 7.88 with a broad 5000K light (2 frames better, 19 worse), and 8.12–8.19 with white LED estimates. With no correction it is 7.76. Hue error 19.3°, 13.5° and 21.5° for the broad light, so only greens improve | Keep the fitted correction |
| Predicted correction for narrowband RGB, a light these scans didn't use | Color error 7.45 and neutral cast 3.66, better than the estimates of the real light, mainly through a weaker red row | The model's light dependence isn't supported by these scores |
| Direction and strength, against the fitted correction | Cosine similarity 0.86. The fit was about a third as strong as the prediction. The model at half strength scores 7.65, against a median of 9.32 and a best of 7.46 for 24 random corrections of that strength | Estimate strength from scans |
| Fitted correction with the model's green row | Color error 8.00 halfway and 8.42 in full, 20 frames worse | Reject |
| Fitted correction with the model's blue row, and saturation about 1.0 | Color error 7.35 and neutral cast 3.67, with 17 frames better and 1 worse. Hue error 17.3°, 11.6° and 17.9°. The change is −0.20, with a 95% range of −0.45 to +0.06 when resampling by roll, and the row was chosen on these same frames. Across other lights and dye shifts: 7.35–7.49. By eye on a contact sheet it reads marginally less saturated, with no significant difference | Don't adopt: too small to tell from zero, and not visible enough. It would need frames not used to choose it |
| Sensitivity of the prediction | The blue-from-green term is −0.88 for the base case. It moves to −0.46 with magenta dye shifted 15 nm, and −1.53 with dye side absorptions added. Lights give −0.59 to −1.24 | Not reliable enough to generate a matrix without real dye data and the light's spectrum |
| Prediction across the 28 cameras in the database, with one light | Blue-from-green from −0.41 to −2.40 (standard deviation 0.41), and red-from-green from −0.12 to −1.11 | A correction fitted to one camera may not suit others. No per-camera matrices on this evidence, and a second camera could not be tested this way: the database had no curves for the Fujifilm camera tested |

The sensor database is under CC BY-NC-SA. The shipping correction comes from a fit to photographs and chart frames.

</details>

### One correction across cameras

Model 8 uses starting gray curves averaged across cameras and a single correction fitted to photographs and chart frames, with saturation set to 0.97. Separate fits per camera had too few examples. Mapping each camera to the original D5100 with its raw color matrices did not improve the fit.

Color error fell from 7.30 to 6.58 on the Main set and from 10.23 to 9.16 on the Online set. Most of the 27 cameras contributed just one to five frames. The charts came from two cameras. [Models 7 and 8 Compared](model-7-and-8.md) shows the changes by hue and by frame.

<details>
<summary>Fits, excluded frames and visual checks</summary>

Model 7's starting curves, crosstalk correction and saturation came from 22 Main set frames made with one camera and one light. To test how well they transferred, the study added 49 Online set frames from 26 other cameras. Seven more Online set frames were scored separately and excluded from every fit because the engine misread the film base or the film lacked the usual orange mask. An ad hoc chart check used four frames from two cameras and the chart's published colors.

Fits run on a model of the conversion's last steps that matches the engine to 1 part in 255, on about 4000 cells per frame. A fit minimizes the difference from the reference with each frame's average difference removed, so casts, which belong to the gray curves, don't steer the matrix. Cast-free color error is color error measured the same way. Final scores come from conversions by the engine itself, per pixel, under the Neutral curve, where model 7 scores color error 7.30 on the Main set and 10.23 on the Online set.

| Tested | Effect | Decision |
| --- | --- | --- |
| Model 7 across cameras, on the fitting model, which scores lower than the engine | Cast-free color error 6.90 on the Online set against 4.51 on the Main set, and color error 9.94 against 6.41, so a third of the gap is casts. No maker stands out: Canon 7.5, Fujifilm 5.6, other Nikons 5.0, Panasonic 7.4, Sony 7.8, with as much spread inside a maker as between makers. Greens drift 22° on the Online set against 10° | The gap isn't one camera's sensor |
| The D5100 correction against none, on the Online set | Cast-free 6.90 against 7.06 with saturation set again | It carries over to cameras it wasn't fitted to |
| One correction refitted on all cameras, each camera scored while left out | Cast-free 6.53 on the Online set against 6.90, better on 20 of the 27 cameras, the D5100 among them, and worse on 7. Every value stayed within a standard deviation of 0.04 as cameras were left out, and within 0.05 without any D5100 frame | Keep one correction across cameras |
| A correction per camera | Cast-free 5.88 on the frames each was fitted to, with one to five frames for most cameras and seven values to fit | Not adopted: too little data, and no sign it is needed |
| Each camera's signals mapped onto the D5100's with the color matrices in the raw files, before converting | Cast-free 6.92 against 6.90. Corrections fitted per camera spread as widely after the mapping as before, and the fitted gray curves didn't move | Not adopted. The camera dependence predicted from spectra doesn't show in these scans |
| Starting gray curves averaged over both sets, in place of the D5100 average | Fitted curves on the Online set put a neutral's blue density at 1.19 where green is 1, against 1.02 for the old start, alike for every maker. Color error 6.79 on the Main set and 9.53 on the Online set. Curves averaged from the Online set alone improved the Main set as much. Gray patches of the chart frames lost about a sixth of their chroma. 22 frames better by more than 1 and 6 worse, the worst two dominated by foliage | Adopt, as the second pass of the averaging: a third pass moves each value by under 0.02 |
| Correction and saturation refitted on the photographs and chart frames together, with the new starting curves | Color error reached 6.58 on the Main set and 9.16 on the Online set. Green hue drift fell from 17.1° to 12.1° and from 30.3° to 25.5°, respectively. 43 of 71 frames better by more than 0.5 and 8 worse. | Adopt, with saturation 0.97 |
| The combined fit, judged by eye on 105 frames, 27 of them without a reference conversion | 78 preferred with the new values, 6 with the old, 21 no preference. The new values were preferred on 7 of the 10 frames whose color error rose | Adopt as model 8 |
| Frames that got worse | Two frames scanned through window mounts, already misread, turn green with the new starting curves. On one strip holding two pictures the gray search lands on another solution and the frame turns yellow. Milder starting curves, from the first pass of the averaging, kept about 90% of the gain and halved that swing | Keep the second pass. These frames have no solid neutral line for the search to hold, so small changes to the starting curves can change the fit |

The fit to photographs alone lowered color difference on the chart frames from 12.9 to 11.5. The chart-only fit also improved both sets of photographs.

</details>

### Exposure and the toe

The exposure anchor gives equal weight to highlights and the scene mean. The worst brightness error across the three original groups was 15.9, compared with 17.8 for highlights alone and 23.1 for the mean alone. Center weighting made little difference. A preference for textured areas failed to improve scores on rolls left out of the fit.

The shared exponential toe expands shadows. Its constants and a film gamma of 0.7 were chosen on the first 14 frames. Brightness error fell in all three groups. Lower gamma values and a gamma fitted to the density range of each frame scored worse.

<details>
<summary>Highlight, scene and texture measurements</summary>

| Tested | Effect | Decision |
| --- | --- | --- |
| Exposure from highlights and scene average | Brightness error across the three groups: 9.6–15.9 with the mix, 11.3–17.8 on highlights alone, 9.0–23.1 on the average alone. About 8 is the best any per-frame value reaches | Keep the mix, for its better worst case |
| Center-weighted scene average | Within about 1 of the plain average | Drop |
| Give weight only to textured cells of four blocks, selected by their range of average densities | At block widths of 4–16 analysis pixels and thresholds of 0.03–0.12, brightness error was 8.41–9.14, against 8.26 for the original anchor. Under Neutral it was 7.75–8.57 against 7.61 | Reject |
| Move halfway toward the middle of the textured cells' 5–95% range | Brightness error fell to 8.00 (7.38 under Neutral). Applying the same adjustment to all cells gave 8.31 (7.81 under Neutral). On held-out rolls it rose to 8.37 against 8.34, and 8.00 against 7.70 under Neutral. Choosing a separate best anchor for every frame in hindsight gave 7.12 and 6.32 | Reject. The improvement did not carry over to new rolls |
| Shared toe with γ 0.7 | Brightness error improved on all groups. Settings chosen on the original frames | Keep |

</details>

### Black point and contrast

For color film the black point is half the light at the dark end of the picture. Subtracting more improved color scores but cost brightness accuracy. At half strength, color error fell from 7.60 to 7.34 and brightness error from 8.78 to 8.52. On low-contrast pictures such as fog, the high black point can add contrast.

Model 7 replaced clipping below the black point with a smooth roll-off. This kept the scores nearly unchanged and allowed the Blacks slider to recover detail. The saturation gain in the original black point tests predates the model 8 fit.

<details>
<summary>Low contrast, subtraction strength and roll-off</summary>

An ad hoc test used a low-contrast frame outside the original 22. Its automatic conversion looked muddier than the reference conversion. The picture spans 0.85 of green density, and its darkest content sits 0.24 above the film base. Before model 5, the engine counted black from the film base and used one film gamma. The Neutral curve left the picture between L\* 20 and 90, at its 1st and 99th percentiles, where the reference conversion runs from 0.6 to 98. The reference conversion is close to each channel stretched over its own density range.

The variants were tested on the Main set with the current film base detection. Each got its own exposure offset, for the lowest mean brightness error, and its own saturation gain, for the same chroma ratio as the shipped conversion (the conversion's mean chroma over the reference conversion's), so none scores on being darker or more saturated. With its exposure offset set the same way, the shipped conversion scores color error 7.59 and brightness error 8.48 under the fixed preview curve the other tests use, and 7.10 and 8.13 under the Neutral curve. Frames better and worse are counted against those.

| Tested | Effect | Decision |
| --- | --- | --- |
| Apply the reference tone curve to all three channels of that frame | Chroma ratio from 0.64 to 0.96, with color error still about 10. Temperature +20 and Tint +5 then took color error from 10.1 to 6.0. That balance left the sky about 4 pinker and 4 yellower in a\* and b\*, and the sea about 2 pinker and 4 yellower, and refitting the gray curves to the reference conversion as well didn't remove it | The gap is tone and a warmer balance. The gray curves are within about 0.03 density of the reference conversion's neutrals |
| Subtract half the light at the 0.5th percentile of corrected green density, excluding bare film | With a refitted offset, color and brightness errors were 7.35 and 8.26, or 6.95 and 7.61 under Neutral. The gap at the 1st percentile of L\* fell from 11.6 to 5.1. In the central 70% of the scans it fell from 13.2 to 7.4 | Adopt half for color in model 5. The test did not cover black and white |
| Subtract three quarters or all of that light | Color and brightness errors were 7.28 and 8.53 at three quarters, 7.27 and 9.08 in full. Varying the percentile from 0.1 to 2 gave color error 7.35–7.37 at half strength | The larger subtraction cost brightness accuracy |
| Toe placed at the frame's darkest density, not at the film base | Color error 7.53 and brightness error 8.22. With the toe's amount raised from 0.3 to 0.45: 7.50 and 8.21, with 17 frames better and 4 worse by color, and 12 and 10 by brightness. Under the Neutral curve: 6.98 and 7.41, with 19 and 3, and 18 and 4 | Reject for the subtraction: less gain in color and in the shadows, though more in brightness under the Neutral curve |
| Film gamma set per frame from the frame's density range, at a quarter, half and full strength | Color error 7.74, 7.93 and 8.38, and brightness error 8.52, 8.67 and 9.23. At half, 8 frames better and 14 worse by color | Reject |
| Film gamma of 0.65 or 0.6 for every frame | Color error 7.67 and 7.77, and brightness error 8.71 and 9.14. At 0.65, 3 frames better and 19 worse by color. Under the Neutral curve 0.65 is level, at 7.13 and 8.13 | Keep 0.7 |
| What predicts how much more contrast a reference conversion has | Reference conversions have roughly 10–15% more contrast than the conversion under the Neutral curve, depending on the measure. How that relates to a frame's density range wasn't settled: the measure took in film edges and holder, and two frames swing the correlation between −0.1 and −0.6 | No per-frame contrast: the direct test above scored worse |
| The subtraction on that frame | The 1st percentile of L\* fell by 4 at half and by 10 at three quarters, and remained more than 11 units above the corresponding reference value. Color error stayed at 10.1 | That frame's look is contrast and balance, which stay with the sliders. Blacks at −100 alone leaves its 1st percentile of L\* near 6 |
| Half subtraction with the chosen settings for model 5, against model 4 | Color error fell from 7.60 to 7.34, brightness error from 8.78 to 8.52. Under Neutral, 7.21 to 7.00 and 8.84 to 8.38. The gap at the 1st percentile of L\* fell from 10.7 to 4.5. Color improved on 19 frames and worsened on 3 | Change the color anchor offset from 0.1027 to 0.0777 and set saturation to 1.12 in model 5 |
| Parabolic roll-off below twice the black point on two thin frames without shadows | At a black point of 0.12 the film edge had clipped to zero. Roll-off put it at 0.005 of frame white. In one Apple rendering the edge rose from 4 to 10 out of 255, and from 5 to 21 with Blacks +100 | Preserve the order of the darkest values |
| Same roll-off across the Main set | Color and brightness errors held at 7.34 and 8.52, or 7.00 and 8.38 under Neutral. The gap at the 1st percentile of L\* rose from 4.5 to 4.8 | Adopt in model 7 |

The same 22 frames were used to set the strength, exposure offset and saturation gain and to score the result. In an earlier run, five frames had base readings from before model 4. Scores differed by about 0.05, with the same ranking.

</details>

### Saturation

Saturation is applied in linear light after inversion. In an ad hoc test against eight reference conversions of one film stock, color error was 7.77 in linear light and 8.66 with the same adjustment in density. A calibrated 3 × 3 color matrix was outside that test.

## DNG and raw editors

### A scene-linear positive

The positive pixels go into a LinearRaw DNG. With inversion left to a profile on a negative, edits act on the negative and previews depend on the profile reaching the next editor. A rendered export fixes the tone curve. The DNG keeps the tone curve in the profile and preserves highlight data above frame white.

<details>
<summary>Editing and interchange options</summary>

| Approach | How it converts | What you get |
| --- | --- | --- |
| Profile and curves on the raw | Camera profile, tone curves and settings over the negative | Still a negative. Correct only where the profile and settings travel |
| Rendered export | Inverts, then renders to TIFF or JPEG | A positive, but large (TIFF) or lossy (JPEG), with no raw latitude |
| Inversion inside one raw editor | A module in that editor's own pipeline | A positive only inside that editor |

</details>

### Encoding and compression

The writer stores 16-bit integers in linear Rec.2020 with lossless JPEG compression. Float16 failed in Photos and Finder. Linear ProPhoto rendered the same in the editors tested. Black and white uses three equal channels to keep the same file structure. Embedding the original scan would increase the file size.

<details>
<summary>Sample type, primaries, profiles, writer and file size</summary>

| Question | Options | Outcome and why |
| --- | --- | --- |
| Sample format | 16-bit integer, float16, float32 | 16-bit integer: float16 with Deflate works in Adobe apps but fails in Apple's engine |
| Color space | Camera native, linear Rec.2020, linear ProPhoto | Linear Rec.2020: ProPhoto rendered identically in Lightroom Classic, Lightroom mobile and Apple Photos, so the choice stayed with Rec.2020 |
| Reference | Scene-linear, print-referred | Scene-linear: raw tools behave as on a digital photo, with the most headroom. Print-referred gets double contrast from the editor's base curve |
| Where the look lives | Baked in, profile tone curve, left to the user | Profile tone curve: Apple Photos applies only the main profile, so it must be the chosen look |
| Compression | Lossless JPEG, [JPEG XL](https://forum.dxo.com/t/compressed-dng-brought-to-pl9-but-with-a-bug/54494/38) | Lossless JPEG, read in the editors tested. JPEG XL was outside the tested build |
| Writer | Adobe DNG SDK, rawler, a dedicated writer | A minimal writer for LinearRaw and the required tags |
| Black and white | Three equal channels, one channel | Three equal channels in linear Rec.2020, as in the color files. One channel would be about a third of the size, and editors would treat it as a monochrome camera's, but it's untested in Photos and Lightroom. Apple's engine renders the three-channel file gray under the black and white profiles |
| Original in the file | Embedded, left out | Left out: [embedding it is why Denoise DNGs reach about 4× a raw](https://community.adobe.com/t5/lightroom-classic-discussions/why-are-dng-files-produced-bt-denoise-ai-6-times-larger-than-the-orignal/m-p/13748097), against [2–3× for linear DNGs generally](https://lifeafterphotoshop.com/lightroom-now-supports-apple-iphone-13-proraw-dngs-directly/) |

</details>

### Headroom and profiles

At 0.2 of full scale, frame white leaves about 2.32 stops of highlight headroom. The selected profile is the main one because some editors read only that profile. A negative exposure offset on the profile gave inconsistent results. Each profile instead carries its own highlight roll-off, with BaselineExposure set to zero. The shoulder knee at 0.2 was fitted to an editor's rendering of a Neutral frame.

Apple's raw engine misread uneven curve samples. A curve of 1,024 evenly spaced points with fixed endpoints worked across the tested range. Explicit black rendering and white balance tags brought previews and editor renderings closer together.

<details>
<summary>Profiles, black level and compatibility in raw editors</summary>

Hand-made positive DNGs from D5100 samples settled the format. Editors beyond Adobe's and Photos were checked later, with the app's own DNGs. Capture One wasn't checked.

| Tested | Effect | Decision |
| --- | --- | --- |
| 16-bit integer with about 2.3 stops of headroom | Works in Lightroom Classic, Lightroom mobile and Apple Photos, and Highlights and Exposure recover the headroom, except Exposure in Photos (below) | Keep |
| Float16 with Deflate | Works in Adobe apps, fails in Photos and Finder | Reject |
| Several embedded profiles | Lightroom Classic and mobile list all three. In Classic, only the Profile browser shows them. Photos shows no choice but applies the main profile's curve | Embed all three, with the chosen one as main |
| What the headroom keeps | Display clipping is recoverable up to the stored limit, and real loss was 0–0.7% of the picture. On one frame cropped to the image, Whites −100 took display clipping from 3.0% to 0% | Tone shaping stays in the profile curve |
| A profile with no tone curve | Looked blown out | Every profile has a curve, which led to Flat and Vivid, now Hard |
| Initial white balance in Lightroom Classic | None shown until As Shot was reselected | Write `crs:WhiteBalance="As Shot"` in the XMP |
| A shoulder in the profile's own curve, with a −2 EV offset, in Camera Raw | Looks the same as the standard DNG, so Camera Raw follows the curve and adds no compression of its own | Flat can roll off in its curve |
| Flat as the main profile, in Apple Photos | With a −2 EV offset on the main profile it opened too bright: average 188 out of 255, against 147 if the offset were honored and 227 if ignored. Lowering BaselineExposure itself, with +2 EV on the other profiles, fixed it and looks the same in Camera Raw and Finder previews | No exposure offset on the main profile. Since then, no look needs one (below) |
| Black level in Apple's raw engine, on gray ramps through `CIRAWFilter` | By default it subtracts one (`shadowBias` 5), crushing shadows: 8–32% of pixels went black on four frames, against about 0.3% expected. DefaultBlackRender set to None turns it off | Write DefaultBlackRender on every profile |
| ProfileToneCurve in Apple's raw engine, on the same ramps | Unevenly spaced samples are misread at any count: a Flat midtone read 0.27 instead of 0.38. Evenly spaced samples read exactly from about 33 up to 1024. Over 1024, or a curve not reaching (0, 0) and (1, 1), is replaced by a default curve, which also broke Blacks above 0 | 1024 evenly spaced samples, with both ends pinned |
| Data above display white | `CIRAWFilter` and `sips` clip it, and Photos compresses it only partly: Neutral's brightest tones read up to 3 L too bright in Photos. With the roll-off in the curve and BaselineExposure 0, they came within 0.2 L. Camera Raw opened the same (ΔE 0.15) and its sliders behaved as expected | Every curve carries the roll-off, and BaselineExposure is 0 for every look |
| Exports of one frame from Photos and Camera Raw, same file, before and after those changes | Neutral: ΔE 6.10 to 1.37, Photos darker by 4.8 L, then 0.6 L. Flat: ΔE 10.89 to 1.30, darker by 10.7 L, then 0.7 L | Keep. What's left is that lightness difference and about 0.6 toward green in colored areas |
| The same changes in Camera Raw | Opens 0.7 L brighter on Neutral and 1.5 L on Flat, which fits a small black subtraction, about 0.004 linear, going away. No export isolated the tag. The app's preview then matches it within 0.1 L on average, where it was 0.7 L and 1.5 L brighter | Accept: the preview, Camera Raw and Photos end up closer together |

The following readings are the mean and median on an 8-bit scale for two crops at default settings. Camera Raw was outside this test.

| Rendering | Color (D5100) | Black and white (X-Trans) |
| --- | --- | --- |
| Embedded preview | 113, 104 | 154, 172 |
| RawTherapee 5.10 | 112, 105 | 153, 170 |
| Preview on macOS | 109, 101 | 115, 129 |
| Affinity | 72, 58 | 112, 125 |
| darktable 4.6.1 | 54, 47 | 79, 88 |

RawTherapee fits a tone curve to the embedded preview by default. Its neutral profile gave 61 and 54 on the color crop. Affinity and darktable were closer to that rendering. The cause of the darker black and white result in Preview remains unclear.

</details>

### Exposure edits in Photos

On a frame with sun patches, an Exposure adjustment of +0.15 in Apple Photos clipped 7.0% of the image, against 3.3% without the raw adjustment. Raising stored frame white or changing BaselineExposure brought the tone curve closer to a camera raw file's curve but lost highlight data in other editors. Reversal keeps the headroom.

<details>
<summary>Gray ramps and highlight clipping</summary>

| Tested | Effect | Decision |
| --- | --- | --- |
| `boostShadow` in Apple's raw engine | Its default of 0.9 lowers deep shadows slightly, and no tag controlling it was found | Leave it |
| Exposure edits in Apple Photos, on gray ramps and a frame with sun patches, rendered through Photos' own edit pipeline | Editing a raw adds a raw adjustment, and Photos then applies Exposure through a tone curve rebuilt from the main profile's curve at stored 0.2, 0.5 and 0.8. Neutral reads 0.68, 0.94 and 0.99 there, a Nikon raw about 0.43, 0.80 and 0.96. At +0.15 the frame's clipped share rose from 2.5% to 7.0%, against 3.3% without the raw adjustment, and saturated colors near white turned white. A camera NEF with a heavy highlight shows the same artifact in Photos | A limitation of Photos' raw editing, not of the file. The spec gives the workaround |
| Giving Photos camera-like samples, by storing frame white higher or with BaselineExposure +1 and a remapped curve | Photos' edits then follow its unedited rendering, but data above about 2.5–3 times frame white clips, in the file or by default in Apple's engine. On the same frame, the sunlit patches clipped. Clipping in Photos' edits stayed at 6.9% | Reject: it gives up headroom in every editor |

</details>

### Scan metadata

The DNG carries the scan date, exposure, focal length and original file name. The date describes digitization. It cannot establish when the photograph was taken. LibRaw's date handling limits which timestamps can be preserved.

<details>
<summary>EXIF and timestamp tests</summary>

| Tested | Effect | Decision |
| --- | --- | --- |
| The scan's date, exposure and focal length as EXIF, and its file name as OriginalRawFileName | exiftool reads them back as written and its validation reports nothing new. RawTherapee 5.10 and darktable 4.6.1 render the same pixels with and without them. Preview on a Mac opens a B&W frame at the same brightness with and without them, and lists the dates, exposure time, f-number, ISO and focal length. Affinity shows ISO, f-number, focal length and exposure time | Keep |
| Which date LibRaw reads, and how | It keeps one time per file, made with `mktime` from the last of a TIFF-based raw's DateTime, DateTimeOriginal and DateTimeDigitized that it reads: a NEF whose DateTimeOriginal was edited kept its camera date. Read back with `localtime_r`, a date gave the same DNG under UTC, Los Angeles and Auckland, except 02:30 on the day Los Angeles skips that hour, which came out 03:30 there. A Canon CRW's time is stored as seconds and not through `mktime`, by LibRaw's source. No CRW was at hand | Write the date as read. Leave a CRW's out. Say in the spec that the skipped hour is an hour off |

</details>

## Implementation and distribution

### Language and builds

The shared engine is written in Rust. Memory safety in parsers and ease of distribution outweighed the simpler C++ interface to LibRaw. The engine uses a small DNG writer for the subset of the format needed here.

<details>
<summary>Language options and cross-compilation</summary>

| Option | Pros | Cons | Outcome |
| --- | --- | --- | --- |
| Rust | Memory-safe parsing of untrusted files. Easy distribution | LibRaw is C++, so it needs FFI | Chosen |
| C++ | LibRaw and the DNG SDK link directly | Parser memory-safety burden | Rejected |

An engine for Apple Silicon can be built on an Intel Mac. Built that way under emulation, it wrote DNGs byte-identical to those of one built on Apple Silicon, on four scans, and so did one built with the macOS 26.5 SDK in place of 27.2. An engine for Intel doesn't match them: 0.1 to 2.9% of the values differ, by at most 0.03 of 65,535 on average over a frame, but by up to 3,269 in single pixels. So CI builds the apps on Intel runners, and `packaging/macos/local-check.sh` is there to run the tests on an Apple Silicon Mac.

</details>

### Speed and file size

Independent pixel operations and compression of tiles run across cores. Parallel decoding did not help with the tested LibRaw build. One pass of the X-Trans demosaic reduced decode time with little visible change. The tests covered CPU implementations only.

<details>
<summary>Previews, geometry, decoding, compression and folder access</summary>

| Tested | Effect | Decision |
| --- | --- | --- |
| Pixel work on all cores | A preview from 65 ms to 17 ms, a DNG from 1.1 s to 0.8 s, byte-identical to the earlier build on one NEF | Keep |
| Compressing the DNG's tiles on all cores, a row of tiles at a time, so only that row's compressed tiles are held beside the file | On 4 cores with the apps' LibRaw, a 16-megapixel save from 2.7 s to 2.2 s and a 45-megapixel one from 7.0 s to 6.1 s. Sixteen conversions of eleven scans, covering straighten, crop, mirror, a quarter turn and both compressions, are byte-identical to the build before | Keep |
| Straightening on all cores: each pixel reads only the scan, so the split doesn't change it | On 4 cores with the apps' LibRaw, a straightened 16-megapixel save from 2.75 s to 2.45 s and a 45-megapixel one from 7.0 s to 6.3 s. The same sixteen conversions are byte-identical to the build before | Keep |
| Straightening with a Catmull-Rom cubic over the 4 by 4 pixels around each point, held within the nearest 2 by 2, in place of a blend of the nearest 2 by 2 | On a 16-megapixel scan turned 1.5°, the positive keeps 84 to 89% of its pixel-to-pixel detail and grain, against 69 to 78%, and twigs at 400% are visibly crisper. Holding the result within the nearest pixels costs under 1% of that, and leaves no overshoot at a hard edge. A save takes 0.1 s more at 16 megapixels and 0.2 s more at 45 | Keep |
| One pass of the X-Trans demosaic in place of three, on three 24-megapixel RAFs: two color negatives and one black and white | On 4 cores with the apps' LibRaw, a save from 16.5 s to 8.3 s. In the picture the positives differ by a fifth to a third of the pixel-to-pixel grain in each channel, and crops at 400% look the same. The film base moves by under 0.2% and the gray curves' slopes by about 0.001. On synthetic ripples the mean error rises from 0.0413 to 0.0419 | One pass for X-Trans. Bayer sensors keep AHD, and their conversions are byte-identical |
| Decoding frames in parallel, with an OpenMP build of LibRaw | Twelve frames took 162 s, against 4.4 s with the development build and 6.1 s with the app's, each decoding one frame at a time | One decode at a time. The linked LibRaw build isn't thread-safe either |
| File size with lossless JPEG | About 62–64 MB for a 16 MP D5100 scan, on two frames. Other sizes and JPEG XL weren't measured | No change |
| Reading the folder once per request, where listing the frames read it again for each frame | With 500 frames, the frame list from 0.2 s to 3 ms, and finding the DNGs of all 500 from 0.39 s to 7 ms, with the same answers | Keep |
| Showing the preview a camera embeds in its scan, for a frame in the list that has no positive yet | Twelve sample scans each gave one in 3 to 131 ms, turned the way the scan decodes, where decoding a scan takes seconds. It shows the negative, and a DNG that another app rendered shows that rendering | Keep, until the frame is opened or saved |

</details>

### Peak memory while saving

The engine reuses the scan buffer where possible and writes strips or tiles without making a full 16-bit copy. Peak memory fell from 1,150 to 533 MB for a 16-megapixel save on a Mac. Asking the allocator to release freed memory did not help. On the iPhone tested, opening a large scan cost about as much memory as saving one.

<details>
<summary>Buffer reuse and peak memory on Mac, iPad and iPhone</summary>

A phone gives an app a few gigabytes at most, and a full scan is 12 bytes a pixel as 32-bit float RGB: 193 MB at 16 megapixels, 730 MB at 61. Saving one 16-megapixel frame held 1,150 MB at its peak, measured as the process's peak memory footprint on a Mac. It kept the scan, a straightened copy, a cropped copy and a rotated copy at once, even when none of the three changed anything, then a 16-bit copy of the whole positive for the DNG.

| Tested | Effect | Decision |
| --- | --- | --- |
| Converting in the scan's own memory: straightening, cropping, mirroring and a half turn copy nothing when they have nothing to do, and crop, mirror and half turn work in place | One image where there were four. A quarter turn and a straighten still need a second image while they run | Keep |
| Storing samples a strip or a tile at a time, in place of a 16-bit copy of the image | 6 bytes a pixel less | Keep |
| Closing LibRaw before making the float image from its output | Releases about 10 bytes per pixel before allocating the float image | Keep |
| Asking once for the room the DNG's bytes need | 60 MB less at 16 megapixels: no doubling and copying as the file grows | Keep |
| Asking Apple's allocator to hand freed blocks back (`malloc_zone_pressure_relief`) | No effect on the peak | Dropped |

Together: 1,150 MB to 533 MB for a 16-megapixel frame, and 1,803 MB to 1,204 MB for a 24-megapixel X-Trans frame with a quarter turn. Eight conversions of a DNG, a NEF and a RAF, covering every turn, mirror, straighten, crop and both compressions, are byte-identical to the build before. A save takes the same time.

About half of what remains is memory already freed that macOS's allocator keeps for reuse. With that cache off (`MallocLargeCache=0`) the same saves peak at 280 MB and 626 MB, close to what the conversion holds at once: 18 bytes a pixel while decoding, 24 with a quarter turn. iOS keeps such a cache too. On an iPad Air (M3, iOS 27.2) the same 16-megapixel frame with a quarter turn peaked at 704 MB, and saving a roll of 138 frames peaked at 681 MB. Opening a frame peaked at 505 MB. The app held 414 MB as the roll's save ended, 289 MB three seconds later and 36 MB after ten, with nothing asked of the allocator, and asking it then freed nothing more. That iPad allows an app about 5.1 GB.

An iPhone 16 Pro Max (iOS 27.0.1) allows about 3.4 GB. Each frame below was opened, turned a quarter and saved in a run of its own. There's no camera file above 24 megapixels at hand, so the two largest are uncompressed Bayer DNGs written for the test, which show what the conversion holds at that size and not what a camera's own format costs to decode.

| Frame | Peak after opening | Peak after saving |
| --- | --- | --- |
| 16 megapixels, NEF | 513 MB | 719 MB |
| 24 megapixels, X-Trans RAF | 823 MB | 1,068 MB |
| 45 megapixels, written DNG | 1,368 MB | 1,381 MB |
| 60 megapixels, written DNG | 1,806 MB | 1,854 MB |

So a 60-megapixel frame fits there with 1.5 GB to spare, and above 24 megapixels opening a frame costs as much as saving it. After a large save the app can hold up to 1.1 GB for more than a minute: freed memory that neither the allocator gives back when asked nor the engine holds in its cache. It's reused, not added to. Saves of 45, 60, 60, 45 and 16 megapixels in a row peaked at 2,093 MB, 240 MB above the largest alone, and the app was at 23 MB within a minute of the last. The test covered only this phone model.

</details>

### Thread priorities on iOS

Worker threads inherit the priority of the waiting thread, capped at the priority for user-initiated work. This resolved priority inversions during previews. Saves keep the default priority. On an iPad, raising it made no measurable improvement to background saves and lowering it slowed foreground saves.

<details>
<summary>Priority inversion and time per frame</summary>

Work on a whole image is shared out to a thread per core, and the thread that shares it out waits for them. On Apple's systems a thread started the usual way gets the default quality-of-service class, whatever class its starter has. The iOS app's requests reach the engine on a queue of the class for work the user waits for, so each preview had a thread of that class waiting for threads of a lower one: a priority inversion, which Xcode's Thread Performance Checker reported with `for_each_part` in its backtrace.

| Tested | Effect | Decision |
| --- | --- | --- |
| Threads that share out work take the class of the thread that waits for them, the class for drawing and input counting as the one below it | The checker reports nothing for opening a frame and saving a roll, where it reported the inversion before. The split of the work, and so the output, is the same | Keep |
| Lowering the queue's class to the default | Would also end the report, by making what the user waits for less urgent | Rejected |

A save continues off screen as a task iOS shows with its progress, but slower. On the same iPad a roll saved at 1.2 s a frame on screen and 5.8 s a frame off screen. About 1.2 cores were busy either way, and a frame cost 6.7 s of processor time off screen against 1.5 s on screen: the work isn't held back for lack of a turn, it runs on slower or slowed cores.

| Class of the threads that save | On screen | Off screen | Decision |
| --- | --- | --- | --- |
| Default, as threads start | 1.2 s a frame | 5.8 s a frame | Keep |
| The class for work the user waits for | 1.2 s | 5.9 s | No gain. Previews asked for during a save would also lose their lead over it |
| The class for long work with a progress bar | 3.1 s | 7.2 s | Rejected: slower on screen, no faster off it |

Returning to the app restored full speed immediately.

</details>

### License

Reversal uses MPL 2.0 and builds LibRaw under its CDDL 1.0 option. The aim was to keep changes to existing source files open while allowing distribution through app stores. A permissive license would allow those changes to remain private. A source-available license would give up open source distribution.

<details>
<summary>Distribution options, precedents and release sources</summary>

| Option | Pros | Cons | Outcome |
| --- | --- | --- | --- |
| GPL with added permissions | The whole program stays open | Anyone passing it on can remove an added permission (GPL section 7), and LibRaw's LGPL option asks that users can relink it, which is hard to offer through an app store | Rejected |
| [MPL 2.0](https://www.mozilla.org/en-US/MPL/2.0/) | Changes to existing files stay open. Section 3.2 lets the executable go under different terms as long as recipients' source rights stay intact. No conflict with LibRaw under the [CDDL 1.0](https://opensource.org/license/cddl-1-0), whose section 3.5 says much the same | New files in a fork may be closed | Chosen |
| Permissive licenses | Fewest conditions on distribution | Improvements can be closed entirely | Rejected |
| Source-available | Full control over selling it | Not open source | Rejected |

There's App Store precedent for the MPL: [VLC for iOS returned in 2013](https://www.videolan.org/press/ios2out.html) with the MPL 2.0 as the license for that distribution, and [Firefox for iOS](https://github.com/mozilla-mobile/firefox-ios/blob/main/LICENSE) is under it.

The license change left the LibRaw version and build options unchanged. DNGs were byte-identical on three test files. Each release includes the source for LibRaw and the crates.

</details>

## Sources

### Basis of the conversion

Step numbers refer to the [Conversion Method](conversion-method.md).

| Step | Established in the literature | Reversal's own choice |
| --- | --- | --- |
| 3. Density above base | Density as the log of transmittance relative to minimum density. Densities of superimposed dyes add (Giorgianni & Madden, 2008; Hunt, 2004; James, 1977) | Camera channels as the density response, instead of Status M or printing density |
| 4. Gray curves | Layers have different characteristic curves (Eastman Kodak Company, 2026). Gray balance as a function of green density, estimated from near-neutral scene pixels (Terashita, 2000a, 2000b). Per-frame balance from the frame's own densities (Yamana, 1995) | Quadratic with one bend through the base and a small one-way step beside it, fitted per frame. Narrowing band. Light pull toward an average across cameras |
| 5. Crosstalk | Linear masking of unwanted dye absorptions in density, the same form (Hanson & Brewer, 1954, 1955; Hunt, 2004; Yule, 1967). Scanner sensitivity shifted toward a dye's peak (Moore et al., 1991) | Matrix values, fitted across 27 cameras, acting on red–green and blue–green differences |
| 6. Toe | Toe region of the characteristic curve. Toe contrast as a ratio to mid-scale (Brewer et al., 1998; Hurter & Driffield, 1890; James, 1977) | Exponential form and its constants 0.3, 0.35 and −0.3 |
| 7. Back to linear | Antilog of density over negative gamma, as in Cineon (Kennel, 1995; Kennel & Snider, 1993) | γ = 0.7 instead of the conventional 0.6. Anchor from the 99th percentile and the mean. Black point at half the frame's darkest light |
| 8. Saturation | Rec.2020 luminance weights (International Telecommunication Union, 2015) | Gain of 0.97, fitted with the crosstalk correction |
| 10. DNG and profiles | DNG tags and profiles (Adobe Inc., 2023). Lossless JPEG (International Telecommunication Union, 1992). Extended tone operator (Reinhard et al., 2002) | Frame white at 0.2 of full scale. Curve shapes, slopes and roll-off. Tag choices settled by tests in editors |

### References

- Adobe Inc. (2023). *Digital Negative (DNG) specification* (Version 1.7.1.0). https://helpx.adobe.com/camera-raw/desktop/dng-and-file-formats/digital-negative.html
- Brewer, J. C., Keech, J. T., & Sawyer, J. F. (1998). *Color negative films with non-linear characteristic curve shape for telecine transfer applications* (U.S. Patent No. 5,705,327). U.S. Patent and Trademark Office. https://patents.google.com/patent/US5705327
- Buhr, J. D., Goodwin, R. M., Koeng, F. R., & Rivera, J. E. (2001). *Digital photofinishing system including film under exposure gamma, scene balance, contrast normalization, and image sharpening digital image processing* (U.S. Patent No. 6,233,069). U.S. Patent and Trademark Office. https://patents.google.com/patent/US6233069
- Eastman Kodak Company. (2026). *KODAK VISION3 50D color negative film 5203/7203* [Technical data, Publication H-1-5203]. https://www.kodak.com/content/products-brochures/motion-picture/KODAK-VISION3-50D-5203-7203-technical-information.pdf
- Evans, R. M., Hanson, W. T., Jr., & Brewer, W. L. (1953). *Principles of color photography*. Wiley.
- Giorgianni, E. J., & Madden, T. E. (2008). *Digital color management: Encoding solutions* (2nd ed.). Wiley.
- Hanson, W. T., Jr. (1950). Color correction with colored couplers. *Journal of the Optical Society of America, 40*(3), 166–171. https://doi.org/10.1364/JOSA.40.000166
- Hanson, W. T., Jr., & Brewer, W. L. (1954). Subtractive color photography: The role of masks. *Journal of the Optical Society of America, 44*(2), 129–134. https://doi.org/10.1364/JOSA.44.000129
- Hanson, W. T., Jr., & Brewer, W. L. (1955). Subtractive color photography: Spectral sensitivities and masks. *Journal of the Optical Society of America, 45*(6), 476–481. https://doi.org/10.1364/JOSA.45.000476
- Hunt, R. W. G. (2004). *The reproduction of colour* (6th ed.). Wiley.
- Hurter, F., & Driffield, V. C. (1890). Photo-chemical investigations and a new method of determination of the sensitiveness of photographic plates. *Journal of the Society of Chemical Industry, 9*(5), 455–469.
- International Organization for Standardization. (2009). *Photography and graphic technology. Density measurements. Part 3: Spectral conditions* (ISO Standard No. 5-3:2009). https://www.iso.org/standard/52915.html
- International Organization for Standardization. (2013). *Photography and graphic technology. Extended colour encodings for digital image storage, manipulation and interchange. Part 2: Reference output medium metric RGB colour image encoding (ROMM RGB)* (ISO Standard No. 22028-2:2013). https://www.iso.org/standard/56591.html
- International Telecommunication Union. (1992). *Information technology. Digital compression and coding of continuous-tone still images. Requirements and guidelines* (ITU-T Recommendation T.81). https://www.itu.int/rec/T-REC-T.81
- International Telecommunication Union. (2015). *Parameter values for ultra-high definition television systems for production and international programme exchange* (ITU-R Recommendation BT.2020-2). https://www.itu.int/rec/R-REC-BT.2020
- James, T. H. (Ed.). (1977). *The theory of the photographic process* (4th ed.). Macmillan.
- Jiang, J., Liu, D., Gu, J., & Süsstrunk, S. (2013). What is the space of spectral sensitivity functions for digital color cameras? In *2013 IEEE Workshop on Applications of Computer Vision (WACV)* (pp. 168–179). IEEE. https://doi.org/10.1109/WACV.2013.6475015
- Kennel, G. (1995). *Conversion of 10-bit log film data to 8-bit linear or video data for the Cineon digital film system* (Version 2.1). Eastman Kodak Company.
- Kennel, G., & Snider, D. (1993). SMPTE tutorial: Gray-scale transformations of digital film data for display, conversion, and film recording. *SMPTE Journal, 102*(12), 1109–1119. https://doi.org/10.5594/J01652
- LibRaw LLC. (n.d.). *LibRaw* [Computer software]. https://www.libraw.org/
- Lin, Q., Rix, M., Tretter, D. R., & Stokes, M. (2001). *Digital processing of scanned negative films* (U.S. Patent No. 6,204,940). U.S. Patent and Trademark Office. https://patents.google.com/patent/US6204940
- Lin, Q., & Tretter, D. R. (1998). Digital processing of scanned negatives. In *PICS 1998: Image processing, image quality, image capture, systems conference* (pp. 399–404). Society for Imaging Science and Technology.
- Mahy, M., Van Eycken, L., & Oosterlinck, A. (1994). Evaluation of uniform color spaces developed after the adoption of CIELAB and CIELUV. *Color Research and Application, 19*(2), 105–121. https://doi.org/10.1111/j.1520-6378.1994.tb00070.x
- Moore, L. G., Jr., Hrycin, A. L., & Kurtz, A. F. (1991). *Telecine scanning apparatus with spectrally-shifted sensitivities responsive to negative or print film dyes* (U.S. Patent No. 5,003,379). U.S. Patent and Trademark Office. https://patents.google.com/patent/US5003379
- Plutino, A. (2024). Color systems for motion picture film digitization: A critical review. *Color Research and Application, 49*(6), 609–617. https://doi.org/10.1002/col.22946
- Reinhard, E., Stark, M., Shirley, P., & Ferwerda, J. (2002). Photographic tone reproduction for digital images. *ACM Transactions on Graphics, 21*(3), 267–276. https://doi.org/10.1145/566654.566575
- Society of Motion Picture and Television Engineers. (1999). *Spectral conditions defining printing density in motion-picture negative and intermediate films* (SMPTE RP 180-1999). https://pub.smpte.org/pub/rp180/rp0180-1999_stable2006.pdf
- Society of Motion Picture and Television Engineers. (2020). *Academy density exchange encoding (ADX). Encoding Academy printing density (APD) values* (SMPTE ST 2065-3:2020). https://pub.smpte.org/doc/st2065-3/20200909-pub/st2065-3-2020.pdf
- Spaulding, K. E., Giorgianni, E. J., & Woolfe, G. J. (2000). Reference input/output medium metric RGB color encoding (RIMM/ROMM RGB). In *PICS 2000: Image processing, image quality, image capture, systems conference* (pp. 155–163). Society for Imaging Science and Technology.
- Terashita, T. (2000a). *Digital printer and image data conversion method* (U.S. Patent No. 6,160,634). U.S. Patent and Trademark Office. https://patents.google.com/patent/US6160634
- Terashita, T. (2000b). *Digital printer and image data conversion method therefor* (U.S. Patent No. 6,081,343). U.S. Patent and Trademark Office. https://patents.google.com/patent/US6081343
- Yamana, K. (1995). *Gray balance correcting method* (U.S. Patent No. 5,475,493). U.S. Patent and Trademark Office. https://patents.google.com/patent/US5475493
- Yule, J. A. C. (1967). *Principles of color reproduction*. Wiley.

### Additional reading

- [EP0612183B1: density-dependent gray balance](https://patents.google.com/patent/EP0612183B1/de)
- [US5724456: brightness from textured areas of the scene](https://patents.google.com/patent/US5724456)
- [Wikipedia: Cineon](https://en.wikipedia.org/wiki/Cineon)
- [Camera spectral sensitivity database](https://www.gujinwei.org/research/camspec/db.html)
- [Adobe DNG downloads: spec 1.7.1, DNG SDK 1.7.1 build 2611, command-line spec, patent license](https://www.adobe.com/si/support/downloads/dng/dng_sdk.html)
- [Adobe Community: DNG SDK terms of use](https://community.adobe.com/questions-563/adobe-dng-sdk-terms-of-use-licensing-182173)
- [Adobe Community: why Denoise DNGs are so large](https://community.adobe.com/t5/lightroom-classic-discussions/why-are-dng-files-produced-bt-denoise-ai-6-times-larger-than-the-orignal/m-p/13748097)
- [Life After Photoshop: Lightroom and iPhone ProRAW linear DNGs](https://lifeafterphotoshop.com/lightroom-now-supports-apple-iphone-13-proraw-dngs-directly/)
- [DxO forum: DNG 1.7 JPEG XL support across editors](https://forum.dxo.com/t/compressed-dng-brought-to-pl9-but-with-a-bug/54494/38)
- [LibRaw](https://www.libraw.org/) and its [license (LGPL 2.1 / CDDL 1.0)](https://third-party-mirror.googlesource.com/libraw/+/refs/heads/master/LICENSE)
- [DNGLab / rawler on GitHub](https://github.com/dnglab/dnglab)

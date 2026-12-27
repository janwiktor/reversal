# Reversal: Conversion Models 8 and 9 Compared

*Research report · December 2026 · model 8 in the 0.10.0 release and model 9 in the development build that follows it*

On one roll, neutral shadows came out cyan even when the middle grays looked right. The film’s layers responded differently near the base. A second problem showed up at high magnification. When the decoder reconstructed fine lines from the camera’s raw samples, it could introduce flecks of color.

Model 9 changes the gray curves and the way the raw scan is decoded. This report separates their effects, including a case where correcting a cool shadow takes it too far toward olive.

- **Shadow color.** Letting the gray curves change shape close to the film base lowered mean color error from 8.44 to 8.00 on 49 frames from 26 cameras. Six frames from one roll account for most of the gain. On 23 frames from one camera, the error rose slightly, from 5.24 to 5.29.
- **Fine detail.** Temporarily balancing the raw channels reduced false color in a test with known pixel values. On real scans it made little difference to average color error, but occasionally changed which part of the frame supplied the film base.
- **What stayed the same.** The starting curves, crosstalk correction and saturation adopted in [Models 7 and 8 Compared](model-7-and-8.md) carry over. The shared toe, tone profiles and DNG encoding also stay the same.

For formulas see [Conversion Method](conversion-method.md). The [Research Notes](research-notes.md) record the alternatives and tests.

## The gray curves in the shadows

The thinnest parts of a negative become the darkest parts of the positive. At clear film, all three densities are zero. A little way into the picture, the layers may already disagree about gray. On the roll that prompted the change, red density was too low and blue too high for the curves in model 8, by about 0.03–0.04 in the shadows.

Both models learn from near-neutral pixels in the frame. They fit red and blue density as functions of green, then invert those curves to express all three channels on the same scale. Model 8 gives each curve a slope and a bend. In model 9 it can also take a small, smooth step beside the base.

| Part of the fit | Model 8 | Model 9 |
| --- | --- | --- |
| At clear film | Both curves pass through zero | Same |
| Five rounds of looking for grays | Fit slope and bend throughout | Also fit the step in rounds four and five if enough grays remain |
| Step in density | None | Red from −0.04 to 0, blue from 0 to +0.04 |
| Rise at the base | Set by the fitted slope | At least 0.2, with and without the step |

The step reaches 95% of its size by green density 0.15, where the first fitting bin starts. The frame supplies evidence above that point. The shape below it is an assumption about how the layers reach clear film. The fit adjusts slope and bend again, so the change can extend into the midtones.

**Pines.** Look at the shaded side of the trunks and compare it with the pale ground. The shadows lose a little blue. Model 8 is on the left throughout.

![Pines and pale ground in the two conversions](images/model-8-and-9/compare-1.jpg)

Here the red step is −0.0216 and the blue step +0.0107. The graph subtracts the two fitted curves at each green density. The largest separation is in the shadows. Farther up, the change in slope and bend even reverses the sign.

![Change in the red and blue densities of a neutral on the pines frame](images/model-8-and-9/curves.svg)

### Why limit the step?

A step in either direction made 18 of 23 frames worse on the single-camera set in a test with hand-drawn areas. Allowing it from the first round also changed which pixels the search took for gray. On one scan made with filtered light, error rose from 11.4 to 18.6. Waiting until the last two rounds brought it back to 11.3.

Even then, the red curve dipped below zero on 7 of 131 scans. Two different green densities could give the same red density. Where the curve is almost flat, a small change in red from grain can also turn into a large change in the positive.

| Minimum slope at the base | Wider set, color error | Increase in fine red–green variation on two troublesome frames vs. model 8 |
| --- | ---: | ---: |
| None | 7.87 | 43% and 29% |
| 0.1 | 7.96 | 10% and 23% |
| **0.2** | **8.00** | **5% and 15%** |
| 0.3 | 8.05 | 1% and 8% |

Model 9 uses 0.2. This keeps the curves invertible and reduces the speckling at a small cost in average color error. In the two worst patches of the first frame, fine red–green variation still rose by 30–33%. A whole-frame score can hide that.

## The decoder and fine detail

A Bayer or X-Trans sensor records only one channel at each site. To reconstruct the other two, the demosaic uses detail from nearby sites of different colors. Clear orange film can leave blue so far below green that the decoder mistakes the difference in levels for detail.

Model 9 first measures the base on small blocks of the mosaic. It brings the channels to similar levels there, demosaics, then divides out the gains LibRaw actually used. This restores the scale of the channels. It keeps the new estimates of the missing samples. The film base for inversion is measured separately on the decoded scan.

**Shore.** Neither curve takes a step here. The two previews look much alike.

![Bands of rock and water under both models](images/model-8-and-9/compare-5.jpg)

The same frame at full resolution, with each pixel enlarged four times. The crop covers 195 × 130 pixels chosen for a relatively large change. Look for green and magenta flecks along the diagonal edges. The difference is much less obvious at ordinary viewing size.

![A magnified detail of diagonal rock edges in both conversions](images/model-8-and-9/detail.png)

### How much of the lost detail was false?

To get a known value for every channel, the decoder study averaged whole blocks of each scan's mosaic into a smaller RGB picture. Sampling that picture through the same sensor pattern gave a new mosaic to decode. The study kept the conversion fixed and measured root mean square error in color (a\* and b\*) and lightness (L\*) before clipping to sRGB. It repeated the test with simulated shot and read noise.

![Reductions in color and lightness error on 94 Bayer and 18 X-Trans scans, with and without simulated noise](images/model-8-and-9/decode.svg)

On Bayer scans the old decoder exaggerated fine brightness detail in 74 of 94 cases. The median deviation from its true strength fell from 4.5% to 1.4%, though 16 scans moved farther from the right strength. On X-Trans it was 1.1% either way.

These small pictures are unusually sharp per pixel. On the original scans, fine color variation fell by 9% on Bayer and 36% on X-Trans, measured after subtracting a local 9 × 9 mean. That measure includes real detail and noise. Only the reconstructed mosaics tell us how much is error.

Black and white uses the same decoder but skips the color gray curves. On 16 black and white scans, the median lightness error in the reconstruction test fell by 26%. A linear DNG already has all three channels at each pixel and skips the mosaic balance.

## Results against reference positives

The reference study compared untouched conversions with finished positives of the same frames. The single-camera set contains the previous report's 22 frames plus one more. The wider set contains the same 49 shared frames. The shared scans contribute only to the aggregate measurements. Every photograph shown here comes from the author's own scans.

Color error is the distance from the reference in the CIELAB a\*b\* plane, averaged within each picture and then across frames. Lower means closer to that rendering. These tests used aligned picture areas checked by eye and averaged small blocks in linear light. The earlier report scored different pixels, so its model 8 numbers are different.

| Conversion | Single camera, 23 frames | Wider set, 49 frames |
| --- | ---: | ---: |
| Model 8 | 5.24 | 8.44 |
| Model 9 gray curves, previous decoder | 5.29 | 8.00 |
| Model 9 with both changes | 5.34 | 8.02 |

With the gray curves alone, 13 of the 49 wider frames improved by more than 0.5 and 4 worsened by more than 0.5. The six frames of Ektar 100 that prompted the change went from 13.03 to 10.92. The other 43 went from 7.81 to 7.59. On four chart frames measured in drawn areas, mean color error barely moved, from 10.02 to 10.05.

**By eye.** Of 112 color frames, 60 changed visibly in the earlier trial of the step. The reviewer preferred 27 with the step and 4 without, with no preference on 29. Of 20 without reference positives, the split was 12, 2 and 6. This review preceded both the minimum slope and the decoder change. The slope limit visibly moved 8 of the 112 frames back toward model 8. There was no second preference vote on the final pair.

## How much changes on an individual frame?

For this report, 38 color scans from the author's camera were converted three times with the same build of LibRaw, once for each row in the table above. Each run measured its own film base and gray curves automatically, with no roll match or edits. The scans were measured before cropping the illustrations. The pictures show the Neutral rendering. Both sides use the same crop and orientation.

Here the distance is **between the two models**. A large value means the picture changed more, regardless of which version looks better. The calculation uses the picture area of each quarter-size sRGB preview, averaged in 4 × 4 blocks in linear light and converted to CIELAB under D65. It includes the shadows. The enlarged detail above comes from a separate full-resolution conversion.

![Individual frame changes grouped by whether the final fit used a step](images/model-8-and-9/frames.svg)

The median change was 0.49. On 26 frames neither curve took a step and the median was 0.36. On the other 12 it was 1.57. The groups overlap. On the most changed frame without a step, the automatic base reading moved from one edge of the scan to the other. The blue reading changed by 4.1% and the picture moved by 1.98.

**Sunlit corner.** The shaded facade loses some purple. The gray curves alone moved the frame by 1.84. With the new decoder as well, the distance from model 8 was 1.90.

![Detail of windows on the shaded and sunny sides of a building](images/model-8-and-9/compare-4.jpg)

**Dark wall.** This frame changed the most of the 38, by 2.84. The wall behind the ladder goes from violet toward olive. In the reference study the gray-curve change made this frame worse by 2.5, yet the reviewer preferred it with the step. The score and the preference answer different questions.

![Shadows behind a ladder on a dark wall](images/model-8-and-9/compare-3.jpg)

**Horses.** Only red takes a step here. The shaded grass shifts slightly, but the foreground horse still looks blue. The limits that protect shadow detail also leave some casts in place.

![Two horses in sun and shade](images/model-8-and-9/compare-2.jpg)

## Opening an older roll

Reversal measures frames again under the new model and keeps manual adjustments. A shared film base needs separate handling because it stores RGB readings from the old decoder. On a synthetic multiple exposure, reusing the old reading gave a neutral patch a strong green cast. Changing the gray curves alone did not cause it.

With at least two matched frames left, the app offers **Measure Again**, **Reset** or **Cancel** for an incompatible match. With one left, it offers Reset or Cancel. Older rolls did not save the checked references, so measuring again opens reference review. Reset returns frames to their own detected or custom base. Crop and Develop settings survive either choice. Existing DNGs stay as saved. See the [Product Spec](spec.md#opening-a-roll-that-needs-an-update) for the exceptions and recovery paths.

## Decision and limits

The two changes earn their place for different reasons. The step corrects a recurring shadow cast on one roll, with a smaller gain elsewhere. Temporary channel balance reduces reconstruction error on both sensor patterns even where the whole picture barely changes.

The test frames helped determine the limits of the step. A second roll of the same stock under different light would be a stronger test. The reference positives express particular rendering choices, and the 38 fresh comparisons share one camera. They show the range of changes on those scans. They cannot establish how often another photographer will prefer model 9.

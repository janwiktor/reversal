# Reversal: Conversion Models 8 and 9 Compared

> **Working draft.** This document may change.

*Research report · December 2026 · model 8 in release 0.10.0 · model 9 in 0.11.0 (in development)*

Model 9 addresses two problems reported in scans of color negatives.

- **Cyan shadows.** On one roll, neutral shadows came out cyan even when the middle grays looked right. Model 9 changes how Reversal finds neutral colors in the thinnest parts of the negative.
- **Color artifacts in fine detail.** At high magnification, fine lines could show flecks of color. Model 9 temporarily balances the raw channels while the decoder fills in missing colors.

The [starting curves, crosstalk correction and saturation](model-7-and-8.md#what-changed) carry over from model 8, along with the tone profiles and DNG encoding. [Conversion Method](conversion-method.md) gives the formulas and the [Decision Log](decision-log.md) covers the alternatives.

## Test sets and reference conversions

The **Main set** is the author's own scan library. The author holds publication rights and uses only these scans for photographic examples. The **Online set** consists of files shared with the author online. The author has no authorization to publish or redistribute these files or their conversions.

The **reference conversions** are positive renderings of the same negatives, manually curated by the author in photo editing software (the **reference software**). The Main set references were adjusted by hand. The Online set references used the software's standard settings.

Three comparisons answer different questions.

| Question | Material | What the score means |
| --- | --- | --- |
| How close is the color to the reference conversions? | 23 Main set frames and 49 Online set frames | Lower error means closer agreement with the author's chosen rendering. |
| How well does the decoder reconstruct detail? | An ad hoc test on images with a simulated sensor pattern | The original color at every pixel is known, so the error measures reconstruction accuracy. |
| How different do the two models look? | 38 Main set frames, including the examples below | A larger distance means a bigger change. Either version may be preferred. |

## Results against the reference conversions

This test adds one Main set frame from the same camera to the 22 used in the earlier report. It uses the same 49 Online set frames from 26 other cameras. Reversal used automatic settings. The middle row isolates the effect of the new gray curves, which describe how film records neutral colors.

**Color error** is the average difference in color, ignoring lightness. In CIELAB, L\* measures lightness, a\* runs from green to red and b\* from blue to yellow. The test averages distances in the a\*b\* plane within each picture, then across frames. The [scoring areas](decision-log.md#how-to-read-the-scores) differ from the earlier report, so the model 8 scores differ too.

| Conversion | Main set, 23 frames | Online set, 49 frames |
| --- | ---: | ---: |
| Model 8 | 5.24 | 8.44 |
| Model 9 gray curves, previous decoder | 5.29 | 8.00 |
| Model 9 with both changes | 5.34 | 8.02 |

Most of the gain on the Online set came from one roll. With the new gray curves alone, 13 of the 49 frames improved by more than 0.5 and 4 worsened by more than 0.5. The six frames on that roll of Ektar 100 went from 13.03 to 10.92. The other 43 went from 7.81 to 7.59. On the Main set, error rose slightly with each change.

In an ad hoc check of four chart frames using hand-drawn areas, mean color error barely moved, from 10.02 to 10.05.

## The gray curves in the shadows

The **film base** is the clear, unexposed part of the developed negative. **Density** measures how much light the film blocks relative to that base. A density of zero means the same transmission as clear film. The thinnest parts of the negative become the darkest parts of the positive. Even close to the base, the three dye layers can respond differently to a neutral subject. On the roll that prompted the change, red density was too low and blue too high for the curves in model 8, by about 0.03–0.04 in the shadows.

Each **gray curve** predicts how much red or blue density a neutral subject should have at a given green density. Both models estimate those curves from near-neutral pixels in the frame, then invert them to put all three channels on the same scale. Model 8 gives each curve a slope and a bend. In model 9 it can also take a small, smooth step beside the base.

| Part of the fit | Model 8 | Model 9 |
| --- | --- | --- |
| At clear film | Both curves pass through zero | Same |
| Five rounds of looking for grays | Fit slope and bend throughout | Also fit the step in rounds four and five if enough grays remain |
| Step in density | None | Red from −0.04 to 0, blue from 0 to +0.04 |
| Rise at the base | Set by the fitted slope | At least 0.2, with and without the step |

The **step** gradually shifts the curve to one side while keeping it anchored at zero. It reaches 95% of its size by green density 0.15. Only pixels above that density contribute to the fit. The shape below it is an assumption about how the layers reach clear film. The fit adjusts slope and bend again, so the change can extend into the midtones.

**Pines.** Look at the shaded side of the trunks and compare it with the pale ground. The shadows lose a little blue. Model 8 is on the left throughout.

![Pines and pale ground in the two conversions](images/model-8-and-9/compare-1.jpg)

Here the red step is −0.0216 and the blue step +0.0107. The graph subtracts the two fitted curves at each green density. The largest separation is in the shadows. Farther up, the change in slope and bend even reverses the sign.

![Change in the red and blue densities of a neutral on the pines frame](images/model-8-and-9/curves.svg)

### Why limit the step?

Allowing each layer to step either way increased color error on 18 of the 23 Main set frames in a test with hand-drawn areas. Allowing it from the first round also changed which pixels the search took for gray. On one scan made with filtered light, error rose from 11.4 to 18.6. Waiting until the last two rounds brought it back to 11.3.

Before the slope limit was added, the red curve dipped below zero on 7 of the 131 scans in an ad hoc check. Two different green densities could give the same red density. Where the curve is almost flat, a small change in red from grain can also turn into a large change in the positive.

| Minimum slope at the base | Online set, color error | Increase in fine red–green variation on two troublesome frames vs. model 8 |
| --- | ---: | ---: |
| None | 7.87 | 43% and 29% |
| 0.1 | 7.96 | 10% and 23% |
| **0.2** | **8.00** | **5% and 15%** |
| 0.3 | 8.05 | 1% and 8% |

Model 9 uses 0.2. This keeps the curves invertible and reduces the speckling at a small cost in average color error. In the two worst patches of the first frame, fine red–green variation still rose by 30–33%. A whole-frame score can hide that.

### What the reviewer saw

Of 112 color frames, 60 changed visibly in the earlier trial of the step. The reviewer preferred 27 with the step and 4 without, with no preference on 29. Among the 20 changed frames without reference conversions, the reviewer preferred 12 with the step and 2 without, with no preference on 6. This review preceded both the minimum slope and the decoder change. The slope limit visibly moved 8 of the 112 frames back toward model 8. There was no second preference vote on the final pair.

## The decoder and fine detail

A Bayer or X-Trans sensor records only one channel at each site. This pattern of samples is the **mosaic**. The decoder estimates the two missing channels from nearby samples, a process called **demosaicing**. Clear orange film can leave blue so far below green that the decoder mistakes the difference in levels for detail.

Model 9 first measures the base on small blocks of the mosaic. The raw decoder, LibRaw, scales the channels to similar levels at the base. After demosaicing, Reversal divides out the gains LibRaw actually applied. This restores the channel scale while keeping the new estimates of the missing samples. The film base for inversion is measured separately on the decoded scan.

**Shore.** Neither curve takes a step here. The two previews look much alike.

![Bands of rock and water under both models](images/model-8-and-9/compare-5.jpg)

The detail below shows the same frame at full resolution, with each pixel enlarged four times. The crop covers 195 × 130 pixels chosen for a relatively large change. Look for green and magenta flecks along the diagonal edges. The difference is much less obvious at ordinary viewing size.

![A magnified detail of diagonal rock edges in both conversions](images/model-8-and-9/detail.png)

### How accurately does the decoder reconstruct detail?

The decoder test used 94 Bayer and 18 X-Trans color scans. Averaging whole blocks of each scan’s mosaic produced a smaller RGB picture with a known value for every channel at every pixel. Sampling that picture through the same sensor pattern gave a new mosaic to decode. The study kept the conversion fixed and measured root mean square error in color (a\* and b\*) and lightness (L\*) before clipping to sRGB. It repeated the test with simulated shot and read noise.

![Reductions in color and lightness error on 94 Bayer and 18 X-Trans scans, with and without simulated noise](images/model-8-and-9/decode.svg)

On Bayer scans the old decoder exaggerated fine brightness detail in 74 of 94 cases. The median deviation from its true strength fell from 4.5% to 1.4%, though 16 scans moved farther from the right strength. On X-Trans it was 1.1% either way.

These small pictures are unusually sharp per pixel. On the original scans, fine color variation fell by 9% on Bayer and 36% on X-Trans, measured after subtracting a local 9 × 9 mean. That measure includes real detail and noise. Only the reconstructed mosaics tell us how much is error.

Black and white uses the same decoder but skips the color gray curves. On 16 black and white scans, the median lightness error in the reconstruction test fell by 26%. A linear DNG already has all three channels at each pixel and skips the mosaic balance.

## How much changes on an individual frame?

For this comparison, the engine converted 38 color frames from the Main set three times with the same build of LibRaw. The three runs correspond to the rows in the [color error table](#results-against-the-reference-conversions). Each run measured its own film base and gray curves automatically, with no roll match or edits. The scans were measured before cropping the illustrations. The pictures show the Neutral rendering. Both sides use the same crop and orientation.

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

With at least two matched frames left, the app offers **Measure Again**, **Reset** or **Cancel** for an incompatible match. With one left, it offers Reset or Cancel. Here, a **reference frame** is a negative selected to measure the shared base. Older rolls did not record that selection, so measuring again opens the list for review. Reset returns frames to their own detected or custom base. Crop and Develop settings survive either choice. Existing DNGs stay as saved. See the [Product Spec](spec.md#opening-a-roll-that-needs-an-update) for the exceptions and recovery paths.

## Decision and limits

The step reduces a recurring shadow cast on one roll. The improvement is smaller on the rest of the Online set. Temporary channel balance reduces reconstruction error on both sensor patterns even where the whole picture barely changes.

The test frames helped determine the limits of the step. A second roll of the same stock under different light would be a stronger test. The reference conversions reflect the author’s choices, and the 38 direct comparisons share one camera. They show the range of changes on those scans. They cannot establish how often another photographer will prefer model 9.

# Reversal: Conversion Models 7 and 8 Compared

> **Working draft.** This document may change.

*Research report · December 2026 · model 7 is the conversion of engine 0.7.0 and 0.8.0, model 8 of engine 0.9.0*

Model 7 used one camera and one light source to set the starting gray curves, the crosstalk correction and the built-in saturation. Model 8 fits those same constants to scans from 27 cameras. This report asks which changes helped, which frames got worse and how the measurements compared with the author's judgment.

For the full conversion see [Conversion Method](conversion-method.md). The [Decision Log](decision-log.md) describes the alternatives tested.

Gray curves describe how the film records neutral colors. The starting curves give the search for grays a first estimate. Crosstalk correction compensates for the overlap between the colors recorded by the dye layers. Saturation controls how far colors lie from gray.

## Test sets and method

| Test set | Source and publication rights | Frames used in the fit |
| --- | --- | --- |
| **Main set** | The author's own scans. The author holds publication rights and uses these scans for all photographic examples. | 22 color frames from 6 rolls scanned with a Nikon D5100 |
| **Online set** | Files shared with the author online. Publication and redistribution of the files and their conversions are not authorized. | 49 color frames from 26 other cameras |

The **reference conversions** are positive renderings of the same negatives, manually curated by the author in photo editing software (the **reference software**). The Main set references were adjusted by hand. The Online set references used the software's standard settings. These references reflect a rendering choice. They cannot establish the original colors of the scene.

Seven additional Online set frames were scored separately and excluded from every fit. Their film base was misread or their film lacked the usual orange mask.

**Fitting** means choosing constants to minimize the difference from the reference conversions. A simplified calculation of the last steps agrees with the engine to 1 part in 255. The fit removes each frame's average color difference so an overall tint, or cast, does not steer the crosstalk correction.

**Scoring** uses the engine's Neutral rendering unless the test specifies the simplified calculation. In CIELAB, L\* measures lightness, a\* runs from green to red and b\* from blue to yellow. Color error is the average distance from the reference in the a\*b\* plane. Cast-free error first removes the frame's average color difference. Hue drift measures the average angular difference within a hue family. Lower scores mean closer agreement with the chosen rendering.

An **ad hoc chart test** compared four frames from two cameras with the chart's published colors. It aligned lightness on a middle gray and averaged the CIELAB difference over 18 colored patches. Film stock, processing and lighting varied, so the chart is a second check on the photographs.

## Summary

- **The correction wasn't tied to one camera.** Model 7's crosstalk correction, fitted to a Nikon D5100, also lowers the error on scans from 26 other cameras, taken together. A correction per camera isn't supported by the data.
- **The larger gain is in where the gray curves start.** Model 7's starting curves lay away from where the other cameras' frames end up, mostly in blue.
- **Color error falls by about 10% on both sets.** It goes from 7.30 to 6.58 on the Main set and from 10.23 to 9.16 on the Online set.
- **By eye, on 105 frames,** 78 were preferred with model 8, 6 with model 7, and 21 showed no preference.
- **Three frames get clearly worse.** None of them gives the gray search enough neutrals to hold on to, and on two the film base was already misread. Those are weaknesses of the search and of film base detection, which the new starting curves expose but don't cause.
- Black and white conversion is the same in both models.

## What changed

| Constant | Model 7 | Model 8 |
| --- | --- | --- |
| Gray curve start, red (bend, slope) | −0.2008, 0.9564 | −0.0520, 0.8481 |
| Gray curve start, blue (bend, slope) | +0.1883, 0.8340 | +0.1701, 0.9823 |
| Crosstalk, red−green from (red−green, blue−green) | 1.1532, 0.3195 | 1.2493, 0.1800 |
| Crosstalk, blue−green from (red−green, blue−green) | 0.0973, 1.3271 | −0.0064, 1.6991 |
| Crosstalk, shift of green from (red−green, blue−green) | −0.0460, −0.1033 | +0.1645, −0.1247 |
| Built-in saturation | 1.12 | 0.97 |

Nothing else differs: film base detection, the gray search and its bands, the pull toward the starting curves, the black point, the tone curves and the DNG are the same.

### The gray curves' start

Each frame fits its own gray curves, which map red and blue density onto green density for a neutral. The fit starts from fixed curves and is pulled lightly back toward them. The thin lines below are the curves each frame ended with under model 7. The Main set frames sit close to model 7's start, measured on the same camera. The Online set frames run higher in blue. Model 8's start lies between the two groups.

Model 8's start is the average of the curves fitted to all 71 frames, taken in two passes. The first pass averages the fits that began from model 7's start. The second repeats the averaging with fits that began from the first pass's result. A third pass would move each value by under 0.02.

![Each frame's fitted gray curves and the two starting curves](images/model-7-and-8/gray-curves.svg)

The same at one density, as a histogram. In blue, model 7's start sits at the low edge of where the frames' own fits land.

![Where a neutral lands at green density 1.0](images/model-7-and-8/gray-histogram.svg)

### Crosstalk and saturation

The figure converts one set of film densities, three rings of hues around gray, with each model's crosstalk correction and saturation. Grays don't move. Greens lose some saturation and shift toward yellow, reds and magentas pull in, and blues and yellows stretch a little. In pictures, foliage moves from blue-green toward yellow-green and warm tones warm slightly.

![The same film densities converted by each model](images/model-7-and-8/color-shift.svg)

## Was model 7 bound to one camera?

No. The tests agree, each run with model 7's starting curves. These scores come from the fitting model, on a sample of each frame, so they run lower than the engine's per-pixel scores in the next section:

| Crosstalk correction | Main set, cast-free | Online set, cast-free |
| --- | --- | --- |
| No correction, saturation refitted | 4.84 | 7.06 |
| Model 7's, fitted to the D5100 | 4.51 | 6.90 |
| Refitted on all cameras, each camera scored while left out | 4.46 | 6.53 |
| Fitted to each camera alone, scored on the same frames | 4.50 | 5.88 |
| Model 7's, after mapping each camera's signals onto the D5100's with the color matrices in the raw files | n/a | 6.92 |

- Model 7's correction beats no correction on cameras it never saw.
- A correction refitted on all cameras is better on 20 of the 27 cameras, the D5100 included, while each is left out of the fit, and worse on 7.
- A correction per camera gains 0.65 over the refitted one on the frames it was fitted to, with one to five frames for most cameras and seven values to fit, so most of that gain is the fit following its own frames. On the Main set it gains nothing: the fits also weigh lightness, which this score leaves out, so a correction fitted to the D5100 alone scores no better there than one fitted without it.
- Mapping each sensor onto the D5100's changes nothing. A raw file's color matrix describes how a sensor sees daylight scenes, not three dyes against a backlight.

The next figure shows each value of the correction two ways. Fitted to one camera at a time, the values scatter widely. Fitted to all cameras but one, they barely move, whichever camera is left out, the D5100 included.

![Values of the correction, fitted per camera and with each camera left out](images/model-7-and-8/stability.svg)

Split by camera maker, none stands out once casts are removed, and the spread inside a maker is as wide as between makers. Panasonic is the one group whose color error rises with model 8: two of its five frames are dominated by foliage, a case discussed below. Its cast-free error still falls.

![Color error by camera, model 7 and model 8](images/model-7-and-8/makers.svg)

## Results by measurement

The two changes were tested apart and together:

| Conversion | Main set, color error | Main set, cast-free | Online set, color error | Online set, cast-free |
| --- | --- | --- | --- | --- |
| Model 7 | 7.30 | 5.54 | 10.23 | 7.34 |
| New crosstalk and saturation only | 7.03 | 5.44 | 9.98 | 6.89 |
| New starting curves only | 6.79 | 5.37 | 9.53 | 7.01 |
| Model 8 | 6.58 | 5.28 | 9.16 | 6.57 |

The two gains roughly add. On the Online set the starting curves account for most of the fall in the drift of warm hues and greens. On the Main set the two changes cut those drifts about equally. Only the crosstalk correction cuts the drift of blues. Hue drift of greens falls from 17.1° to 12.1° on the Main set and from 30.3° to 25.5° on the Online set. Brightness is unchanged. Chroma measures distance from gray in the a\*b\* plane. The ratio of mean chroma in Reversal to mean chroma in the reference conversions goes from 0.90 to 0.97 on the Main set and from 0.88 to 0.91 on the Online set.

![Error and hue drift for model 7, each change alone and model 8](images/model-7-and-8/steps.svg)

Frame by frame, most points sit under the diagonal. Of 71 frames, 43 improve by more than 0.5, 8 get worse by more than 0.5 and 20 stay within 0.5. The gray points are frames left out of the fits.

![Each frame's color error under model 7 and model 8](images/model-7-and-8/frames.svg)

The same changes as a histogram:

![How much each frame's color error changes](images/model-7-and-8/change.svg)

Two checks guard against a fit that only follows its own frames:

- Starting curves averaged from the Online set alone improve the Main set about as much as the adopted ones, and the Main set had no part in them.
- With model 8's starting curves in place, a correction fitted without the Main set scores color error 5.73 on the Main set against 5.95 for model 7's correction, and one fitted without the Online set scores 9.02 on the Online set against 9.26, both on the fitting model's scale.

### Color chart

Color difference from the chart's published colors falls on all four frames, by 1.5 to 2.7, and the chroma of the gray patches falls from a mean of 6.2 to 5.4. Hue error falls on three frames and rises on one, from 5.1° to 6.0°.

Patch by patch the result is mixed. The figure shows the 18 colored patches in the a\*b\* plane, as the mean of the four frames with the tint of the grays removed, and the published colors as squares. The patches furthest off under model 7 end closer: red, moderate red, purple and the blues. Yellow, yellow-green, green and magenta end further away. In all, 9 patches end closer and 8 further, and the mean distance goes from 9.5 to 8.8.

![Color chart patches under model 7 and model 8](images/model-7-and-8/chart.svg)

A correction fitted to the chart frames alone also improves both sets of photographs, and one fitted to the photographs alone improves the chart frames, so the photographs and the chart point the same way.

## Results by eye

The author judged 105 frames side by side, model 7 against model 8, with each side labeled: 71 frames used in the fits, the seven excluded frames and 27 additional scans without a reference conversion. Model 8 was preferred on 78, model 7 on 6, and 21 showed no preference.

![Verdicts by eye, grouped by what the measured error did](images/model-7-and-8/verdicts.svg)

Model 8 was preferred on 7 of the 10 frames whose color error rose by more than 0.5, so the error against the references understates model 8.

The examples below use Main set scans at automatic settings, with model 7 on the left and model 8 on the right.

**Preferred with model 8.** Foliage loses its blue-green tint. This frame's color error rose, from 10.7 to 11.4, and it was still preferred.

![Forest path, model 7 and model 8](images/model-7-and-8/compare-1.jpg)

**Preferred with model 8.** Grass moves from blue-green toward olive. Color error fell from 8.1 to 4.3.

![Field and houses, model 7 and model 8](images/model-7-and-8/compare-2.jpg)

**Preferred with model 8.** Warm colors gain some depth. Color error fell from 7.4 to 6.4.

![Tree in front of a building, model 7 and model 8](images/model-7-and-8/compare-3.jpg)

**No preference.** The sea and the rock barely change. The greenery in the foreground shifts toward olive.

![Shore from above, model 7 and model 8](images/model-7-and-8/compare-4.jpg)

**Preferred with model 7.** Three of the six frames preferred with model 7 are slightly warmer under model 8, with the average color moving by 1 to 4 in a\*b\*. This is one of them. It is dominated by foliage, and its color error rose from 7.0 to 8.9.

![Cut log on a forest floor, model 7 and model 8](images/model-7-and-8/compare-5.jpg)

## Frames that get worse

The other three get clearly worse:

| Frames | What changes | Cause |
| --- | --- | --- |
| Two frames scanned through window mounts, both left out of the fits | A strong green cast | The new starting curves, on frames whose film base was already misread. The new crosstalk correction alone leaves them as they were |
| One strip holding two pictures | Turns yellow: the mean b\* of its pictures goes from −9.5 to +12.9 | The gray search lands on another solution. The new crosstalk correction alone leaves it as it was |

On the strip, the result holds steady while the start moves from model 7's to the Main set's present average and to midway between the two models. It moves to a mean b\* of −1.4 at the first pass of the averaging and reaches +12.9 at the second, which is model 8's. This film's own blue curve lies low, at about 0.90 where green is 1.0. The further the start moves up from it, the fewer of the frame's neutrals fall inside the search's first band of ±0.15, and from the first pass on the search loses them. That is the likely cause, and it wasn't tested further.

![The strip's color and fitted gray curve as the starting curves move from model 7's to model 8's](images/model-7-and-8/strip.svg)

Milder starting curves, from the first pass alone, keep about 90% of the gain (6.65 on the Main set and 9.28 on the Online set) and reduce the swing on the strip. One of its two pictures still comes out warm, and the window-mount frames don't change. That doesn't fix the cause, so model 8 keeps the second pass.

## In the app

Before the decision, a test build carried both models with a switch between them, so the same frames could be adjusted and exported under each. The switch is not part of a release.

Settings saved by an earlier version are measured again under model 8 when a frame is opened in 0.9.0. Adjustments made by hand are kept.

## Decision

Model 8 replaces model 7 in engine 0.9.0. The measured gain is modest and consistent across two samples that share no cameras, the chart frames point the same way as the photographs, and the review by eye favors it by 78 frames to 6.

## Limits and what was not tested

- **Frames with few neutrals.** The three large failures share this: without enough neutrals across densities, the result depends on where the gray search starts. The fix belongs in the search and in film base detection, not in the constants.
- **Foliage.** Frames dominated by greenery lean on the starting curves most. Their measured error rises, though the two worst were preferred with model 8 by eye.
- **Evidence.** The references are renderings, and the four chart frames were shot on different film stocks with nothing controlled, so no test here measures color in absolute terms. Chart frames shot on one film stock, with known light and processing, on more cameras, would settle more than more photographs.
- **Few frames per camera.** Most of the 27 cameras have one to five frames.
- **Not covered:** the strength of the pull toward the starting curves, the widths of the search bands, and how the difference looks after editing in a raw editor.
- **One judge.** The review by eye was one person's, with the models labeled.

# Reversal: Research Notes

> **A working file.** These notes index every choice, test and experiment made along the way, including options that were later replaced or rejected. They are kept for the record, not as a reading guide. For the current method end to end, with its argument and formulas, see [Conversion Method](conversion-method.md).

This doc holds the evidence behind the conversion and file format in the [Product Spec](spec.md): what we found about inverting negatives, the technical options we weighed, and what tests showed. What we chose lives in the spec. The experiments span November and December 2026. For the two most recent changes, see [Models 7 and 8 Compared](model-7-and-8.md) and [Models 8 and 9 Compared](model-8-and-9.md).

## How to read the tests

The **Main set** is the author's own scan library. The author holds publication rights and draws all photographic examples from it. The **Online set** consists of files shared with the author online without publication rights. Only results are published for those files. Ad hoc tests use a separate sample or a special procedure to answer a particular question.

The **reference conversions** are positives of the same frames, manually curated by the author in photo editing software (the **reference software**). The author adjusted the Main set references by hand. The Online set comparisons used the software's standard settings. Scores measure agreement with those choices. The experiment code and reference conversions are unpublished.

The earlier tests use 22 Main set frames from six rolls scanned with a Nikon D5100 unless otherwise stated. The first 14 informed the original fit. The forest and metro rolls added four frames each. Scores predate the current [film base detection](#film-base) unless stated otherwise.

The following measures use CIELAB, where L\* represents lightness and a\* and b\* describe color. Lower values mean closer agreement. [Conversion Method](conversion-method.md#how-to-read-the-scores) explains the scoring areas and why baselines differ.

| Score | What it measures |
| --- | --- |
| Color error | Average difference in color (a\*b\*, or chroma ΔE), ignoring brightness |
| Brightness error | Root mean square difference in L\*, on its 0–100 scale |
| Neutral cast | The tint left on grays: the average a\*b\* difference over near-neutral pixels |
| Hue drift | How many degrees a color's hue sits from the reference conversion |

## Color and negative inversion

### How negatives are usually converted

The usual approaches either keep the file a negative or write a large rendered file. Reversal was built to fill the gap between them.

| Approach | How it converts | What you get |
| --- | --- | --- |
| Profile and curves on the raw | Camera profile, tone curves and settings over the negative | Still a negative; correct only where the profile and settings travel |
| Rendered export | Inverts, then renders to TIFF or JPEG | A positive, but large (TIFF) or lossy (JPEG), with no raw latitude |
| Inversion inside one raw editor | A module in that editor's own pipeline | A positive only inside that editor |

The first approach causes the most trouble in everyday editing. Sliders act on the negative, later curves shift the color balance, previews break where the profile doesn't travel, and leaving the editor means a TIFF or JPEG.

### Inversion model

Naive 1 − x inversion is a known pitfall, and density-based inversion is the industry basis, as in [Cineon printing density](https://en.wikipedia.org/wiki/Cineon). We compared curves or LUTs, per-channel power and a full density model, and chose density. An early plan to mimic enlarger heads and lab scanners with controls was dropped after the first test, because it added nothing over familiar digital controls.

Dividing by the film base cancels a linear gain common to the pixel and the base in each channel. Gains applied before interpolation can still change the reconstructed values. See [Channel balance for the demosaic](#channel-balance-for-the-demosaic).

### Film base

Tested on 25 frames, comparing base values rather than finished images. The Main set comparisons use reference conversions.

| Tested | Effect | Decision |
| --- | --- | --- |
| Largest even patch, against the median of the brightest 3% of pixels | The old method drew a strip through holes and markings, and landed on picture content when no edge showed. The green base moved +0.1% to −6.2% (median about −1.6%); red to green −0.3% to +1.2%, blue to green −1.3% to +0.9% | Adopted after review by eye |
| Reporting frames with no clear film | 5 of 25 reported: 4 barely show a film edge, 1 is a real miss. 1 further frame counted as found from a thin sliver that may not be clear film | Warn instead of marking an unwanted area |
| Sprocket holes cut by the scan's edge, or not clipped, and grainy film: 224 frames, 126 of them reported as having no clear film | On 40 frames the holes hadn't clipped, so the brightest even patches were light through them, about 45% above the film in green. On others, grain made the film's edge uneven pixel by pixel: it varied 6–10% within a cell, against 2–4% on frames that read well. Looking below bright patches too short for a film edge, when they stand 0.1 in density clear of the rest and have even film of that next level around them, and judging a cell by the means of its quarters when the pixel test finds nothing, found the base on 118 more frames, 216 in all. The 98 frames found before read exactly as they did, because the pixel test still comes first. Judged by quarters, smooth picture passes too: 2 frames took a patch of picture at the edge until such a patch had to span a quarter of a side, which gave up 1 frame with a short clear edge. Checked by eye on contact sheets | Adopted. Model version 4 |
| Coarse grain: 5 frames of one roll with clear film all around the picture, all reported as having no clear film; 233 frames in all | A pixel of the clear film varied by 6% of its level, so the means of a cell's quarters differed by 3–8%, and about a third of the cells failed the 5% test: no patch ran a quarter of a side. The light also fell off by 15% across the scan, which left only the brighter side's edge within reach. Letting the quarters differ by 6 times the grain left in their means, with grain measured between neighboring pixels and capped at 8% of the level, and taking in single cells that still fail between two that pass, read the full edge on all 5, within 1% of each other. Such a patch must be two cells thick, since a line one cell thick of textured picture along the edge of a scan with no clear film passed the same way; no frame needed a thinner one. Used in place of the quarter test, it also passed smooth picture brighter than the film's edge and lost 2 frames; as a third search after it, the 220 frames found before read exactly as they did. Of the 8 left, 1 fills the scan, 4 have an edge of a few pixels beside clipped light, 2 are misprocessed film, and on 1 the light falls off by more than 15% along a film edge broken up by holes and markings, so no stretch of it stays within the 7% that counts as one level | Adopted as a third search |
| Searching for the film base only outside the measured area, which is mostly film edge, on the same 233 frames | Narrowing the edge band from 15% of each side to the 7.5% outside the default measured area found 1 frame and lost 1, and moved 9 readings by 2–4%. Setting the level of clear film from the edge band alone, so that bright picture can't raise it, found 1 more frame, of misprocessed film, and with the narrow band took light through holes on 2 frames, reading 81% and 106% high. Neither let a search be dropped: the grain search alone lost 44 frames, and in place of the quarter search it still lost 2. Without the search across the scan, 3 frames whose only clear film is the gap between frames were lost; a square picture in a 3:2 scan relies on it too, since the film beside it lies inside the measured area. Widening the level window from 7% to 10% found the frame with uneven light, and moved 58 readings 4–7% darker by taking in denser film | Not adopted. The edge band, the search across the scan and the 7% window stay |
| Letting the level of clear film drift along a patch, for scans where it falls off across the film, on the same 233 frames and on their centers cropped to 60% and 75%, which are mostly picture | Bare light clips in green and blue, and in red it fell 6.5% across a frame whose clear film fell 10.5%, so light explains only part of it, and no correction of the light was tried. Instead a patch could grow from the brightest clear film through even cells, each within a set step of its neighbor, down to a floor. Used in every search, it lost 1 frame and moved 58 readings 3–12% darker. As further searches after the three, it moved none, and at a 1.5% step and a 20% floor found the frame with uneven light and 1 of misprocessed film, but read smooth picture as film on 11 more of the 60% crops, sky and snow. At a 0.5% step and a 12% floor it found the one frame, 5% darker than its neighbor on the roll, and still read picture on 1 and 2 more crops. That frame needed the grain search: with pixel or quarter evenness alone nothing was found | Not adopted: one frame gained doesn't justify reading picture as film. The 7% window from one level stays |
| How close a patch must be to the brightest even areas | A 10% range lowered the base by up to 7.6% on frames that already read well | Use 7% |
| Current detection on the Main set, against the old one, with the 85% measured area | Color error 7.55 against 7.63, brightness error 8.67 against 8.69, neutral cast 3.82 against 3.77. The old scores came from earlier scripts, so this is close rather than exact | No score penalty; keep |
| No film base, on the Main set: each channel counts density from its own thin end, the 99.5th percentile of light in the measured area, on the argument that nothing on film is thinner than its base. Gray curves, anchor and black point are fitted to those densities the way the engine fits them. Exposure offset and saturation are set again, and scores are under the Neutral curve, where the shipped conversion then scores color error 6.91, brightness error 7.61 and neutral cast 3.34 | With the film edge in the measured area where the scan shows it: 6.82, 7.59 and 2.97, with 12 frames better and 10 worse. The thin end sat 0.04 above the base in green, and blue's 0.015 below green's. With bare film left out, as on a scan cropped to the picture: 7.11, 7.48 and 3.01, with 11 better and 11 worse, and one frame 6.6 worse. Frames with no deep shadows were simulated by also leaving out of these frames everything thinner than 0.1, 0.2 and 0.3 above the base, from the reading and from the scoring: color error 9.27, 11.83 and 15.52 against 6.91, 6.78 and 6.65, with single frames up to 17, 20 and 45 worse. Without gray curves either, red and blue as straight lines of green between each channel's thin and dense ends, on whole frames: 9.9–10.4, neutral cast 7.8–8.6 | Keep the film base. The thin end stands in for it only while the frame holds film near base density, and nothing tested tells the two cases apart. Untested on real frames with no deep shadows. As a floor under the base, see the next row |
| A floor under the film base: no channel may fall more than 0.05 in density below the 99th percentile of light in the measured area, holder and light near clipping left out, and a base raised that way counts as not found. A base found around light through unclipped holes is left alone, since the film beside the holes confirmed it. Tested on the Main set; on 63 raw files from the Online set across 8 formats and 29 cameras, against reference conversions at standard settings, and on 4 frames with a ColorChecker; on 17 of those frames cropped to picture only, as a holder cut tight to the frame shows them, against the same crop converted with the base found on the whole scan; and in an ad hoc check on 189 local color and black and white scans | Main set: no base raised. At the 99.9th percentile two bases rose 0.17–0.21 and one frame's color error by 9.3; without the margin, clear film in the measured area raised 9 bases by 0.01–0.03 and cost a frame up to 1.8. Online set: bases read on an even patch of picture, or on a sliver of falloff at the scan's edge, sat at 0.26–0.77 of the picture's thinnest light. Mean ΔE against the reference conversions fell from 20.6 to 19.3 and the median from 16.3 to 15.3, with 5 frames better by 1.2–25.7 and one, in a window mount, 2.4 worse. On the two ColorChecker frames it changed, colors scored 14.7 and 13.4 against 15.6 and 21.8 before, closer to the chart than the reference conversions on all four frames. Tight crops: median ΔE 8.2 to 5.9, mean 12.2 to 6.0, worst 45.5 to 15.6, and two crops that had passed an edge for clear film at a third of the true base were caught. A frame without deep shadows has no film near base density, and stays up to 0.6 too dark in green. Local scans: 1 of 189 changed, a black and white frame without clear film whose shadows had gone black. Before bases found around holes were left alone, light through sprocket holes that hadn't clipped raised a whole black and white roll by 0.29 | Adopt at the 99th percentile with the 0.05 margin. A frame from a tight holder can't show its own base, so it needs another frame of its roll |

### Sharing a base across a roll

| Tested | Effect | Decision |
| --- | --- | --- |
| Shared base, against each frame's own, on rolls of 8, 4 and 2 scored frames | Color error from 6.41 to 6.38, 6.43 to 6.23, and 14.48 to 12.62. On the last, neutral cast rose from 2.59 to 7.5 | Opt-in, never automatic |
| Sharing gray curves as well | Color error rose to 7.89 and 6.92 on the first two rolls, and 12.71 on the last | Share the base only |
| Spread of readings on nine similar frames | Green base stayed between 0.381 and 0.392 | Flag readings over 6% from the roll's. That the frames share a roll is assumed from their file numbers, and the limit hasn't been tried on a real roll |
| Each frame's base divided by its capture exposure, shutter time × ISO / f-number², before the median, and multiplied back for each frame. Aperture counts only when every frame records one: manual macro lenses record none. Tested on 11 rolls with clear film found on 54 frames, 9 local and 2 from the Online set, taken as rolls from their file numbers or a shared post; and on six frames from one Online set roll against reference conversions at standard settings | Six rolls had frames shot at different exposures, and their bases spread 15–133% in the channel that spread most. At each frame's exposure they spread 0.2–16%, and the Online set roll shot from 1/50 to 1/30 s 7.4% where it had spread 71%. Two of those rolls keep one frame each that differs in color too, likely other film, left out of these figures and still flagged. Rolls shot at one exposure, 1.3–8.0%, don't change. Against the reference conversions, the median at one level had cost three of those six frames 1.3–3.5 ΔE; at each exposure all six score within 0.4 of their own base. In a group of three Online set frames, the only one with clear film read it wrong and put the other two off either way: 5 and 23 ΔE worse than alone at their exposures, 46 and 42 at one level | Adopt. Where any frame lacks a shutter time or ISO, share the base at one level. When frames with clear film set the base, flag frames without it too, since one misread frame can set it |
| A floor under a roll's base when none of its voting frames shows clear film: per channel, the brightest of the frames' 99th percentiles of light in the measured area, each divided by its frame's capture exposure. Tested on 53 frames of 11 rolls cropped to picture only, against each frame's base on the whole scan, with the 99.9th percentile tried too | Frames more than 0.1 off in green: 10 alone, 3 with the roll's base at each exposure, whether or not frames still taken for clear film in their crop vote. Worst green 0.38 to 0.22, mean 0.056 to 0.026, worst color 0.11 to 0.06. The roll left most off is two frames whose film nowhere nears the base, 0.22 too dark. At the 99.9th percentile one roll rose 0.47 in green and 0.25 in color, from one frame's brightest light | Adopt at the 99th percentile, the frame floor's. Only when no voting frame shows clear film: a base read on clear film is surer than any picture. In the app all frames then vote, rather than none, and none is flagged, since each frame's own base is a guess |

### Gray curves

Published minilab patents describe the same family of methods: bin pixels by green density, keep the near-neutral ones, fit red and blue curves per film type, keep a shared toe apart from per-channel balance, and correct in density with a matrix. None of this shows what any shipping scanner does.

The curve, correction, exposure constant and toe were frozen on the original 14 frames. The search method and exposure mix were chosen after seeing the two harder rolls, so their scores on those rolls are optimistic.

| Tested | Effect | Decision |
| --- | --- | --- |
| Per-frame gray curves, against per-channel black and white points | Color error from 10.3 to 7.7 on the original frames, 11.2–18.1 to 8.0 on forest and 13.9–16.0 to 8.0 on metro. Brightness error from 19.8 to 8.8, 17.7–57.7 to 6.7 and 22.7–39.0 to 10.7. Ranges run from a hand-set area to the area as shipped. A prototype with looser alignment and a slightly different mask reached color error 7.7–8.8 | Adopt |
| Curve shape | Color error 8.26 with one bend, 8.81 with two, 8.90 free form | One bend |
| Where the curve is anchored | Color error about 8 through the film base. Anchored on highlights, 16–18, because blue skies aren't neutral. With a free offset from the base, worse on every group, at 15.2 on metro | Through the base |
| Search band for neutral pixels | Narrowing it with equal bins took color error from 14.9 to 9.4 on forest, and from 20.9 to 9.8 on its worst frame | Keep |
| Light pull toward an averaged curve | Color error from 8.26 to 8.10. A fixed 50% blend made it worse, at 9.18 | Keep the light pull |
| One curve per roll, against one per frame | Color error from about 8 to 8.8–12.5 | One per frame |
| RGB or CMY sliders, using the best possible per-frame offsets | Warm hues still drifted 21° | No such controls |

### Hardening the gray search

Tested on the Main set with the current film base detection, where the search used as a baseline scored color error 7.55 and neutral cast 3.82.

| Tested | Effect | Decision |
| --- | --- | --- |
| Stronger pull toward the averaged curve | Color error 7.64 at the lightest step, double today's pull, and 11.42 on the averaged curve alone. Choosing the best pull or blend for each frame with hindsight reaches only 7.07 | Keep today's pull |
| Pull set per frame by how much gray evidence the frame has | Color error 7.73 on rolls held out of choosing the rule, though the best rule reached 7.42 on the frames it was chosen from. Pixel counts, density coverage and spread around the curve predict poorly which frames benefit | Reject |
| Pull toward the roll's own curve instead of the averaged one. Rolls are the set's five groups of file numbers, taken as rolls. The roll curve was pooled from the roll's frames, scored or not, with and without the frame itself. Tested with the black point and the engine's current film base on every frame, under the preview curve, where the search used as a baseline scored color error 7.34 and neutral cast 3.77 | Frames of a roll agree more than frames across rolls: on the scored frames their curves spread 0.45–0.84 times as far within a roll as roll averages do from each other. At 5 times today's pull, color error 7.19–7.21 and neutral cast 3.81–3.84, with 12 frames better and 10 worse. The gain is two frames of one roll, the set's worst, pooled with frames whose place in that roll was a guess: without that roll the change is +0.01 to +0.03, and the largest roll, 8 scored frames and 2 more, got worse at every strength. Choosing the pull alone on held-out rolls kept 7.19–7.21; choosing the pooling as well gave 7.34, level with the shipped search. A blend weighted by each frame's gray evidence scored 7.47–8.03, and the roll curve alone 8.82 | Reject. Untested on a whole roll of 36 frames |
| Leaving foliage hues out of the search | Color error 7.57–7.81 and neutral cast 4.19–4.60 at settings that change results, with a loose setting matching 7.55. Foliage turned teal on two forest frames, where color error rose by up to 6.4, because foliage is much of what the fit has to work with | Reject |
| Leaving sky hues out of the search | Color error 7.66–7.97 at settings that change results. On one forest frame it rose from 7.86 to 17.28 | Reject |
| Leaving foliage out, unless that removes over 15% of a pass's candidate pixels | Color error 7.38 and neutral cast 3.76, with 11 frames better and 3 worse. The guard was chosen after seeing the failures, and nearby settings give 7.33–7.55. One frame gives almost 40% of the gain. On 10 color frames with no reference conversion the average change was 0.53 ΔE, and at most 1.27. Crops looked much the same at contact-sheet size | Don't adopt: too small and too tuned to justify two constants and a hue rule |
| Gray curves measured along the mean of the three densities, or along densities weighted by the light each channel gets through the base, instead of along green | Color error 7.62–7.71 and neutral cast 3.92–4.00, with 3–7 frames better and 8–10 worse. Brightness error 8.68, against 8.67, when tone still came from green, and 8.78–8.96 when it came from the new axis, which darkened tones below L\* 70 by about 0.5 on a typical frame from one camera and 1.5–2 on the other. Green was the least noisy axis almost everywhere, so a steadier fit had little to gain. Gray balance varied between frames scanned together about as much as before on one camera, and slightly more on the other. On 43 frames from two cameras, most changed by less than 1 ΔE. Of the few that changed visibly, one lost a pink cast and the others turned slightly yellower, so no axis looked better overall | Keep green |

### Crosstalk, exposure and toe

| Tested | Effect | Decision |
| --- | --- | --- |
| Density crosstalk correction | Hue drift from 18–21° to 7–12° on blues, and from 5–10° to 2–7° on warm tones. Greens drift about 7–10° further | Keep; greens are still to tune |
| Exposure from highlights and scene average | Brightness error across the three groups: 9.6–15.9 with the mix, 11.3–17.8 on highlights alone, 9.0–23.1 on the average alone. About 8 is the best any per-frame value reaches | Keep the mix, for its better worst case |
| Center-weighted scene average | Within about 1 of the plain average | Drop |
| Exposure measured on textured areas only: a cell of four blocks votes when the blocks' average densities span more than a threshold, so even sky, walls and bare film don't count, as in a patent on brightness from scene analysis. Tested with the black point and the engine's current film base on every frame, where the shipped anchor with its offset set again scores brightness error 8.26, and 7.61 under the Neutral curve | At full strength, no block size from 4 to 16 pixels of the analysis image or threshold from 0.03 to 0.12 beat the shipped anchor: 8.41–9.14, and 7.75–8.57 under Neutral. A half pull toward the middle of the textured cells' 5–95% range reached 8.00, with 12 frames better and 10 worse, and 7.38 under Neutral, with 10 and 12; the same pull toward all cells gave 8.31 and 7.81, so the gain is the texture's. On rolls held out of choosing the settings it scored 8.37 against 8.34, and 8.00 against 7.70 under Neutral. At full strength, against the anchor as shipped, it took the frame whose anchor is furthest from its best from 16.5 to 11.8, and cost another frame 4.5. The best anchor per frame with hindsight reaches 7.12 and 6.32 | Reject: it moves error between frames, and doesn't hold on held-out rolls |
| Shared toe with γ 0.7 | Brightness error improved on all groups; settings chosen on the original frames | Keep |

### Black point and contrast

An ad hoc test used a low-contrast frame outside the original 22. Its automatic conversion looked muddier than the reference conversion. The picture spans 0.85 of green density, and its darkest content sits 0.24 above the film base. The engine counts black from the film base and uses one film gamma, so the Neutral curve left the picture between L\* 20 and 90, at its 1st and 99th percentiles, where the reference conversion runs from 0.6 to 98. The reference conversion is close to each channel stretched over its own density range.

The variants were tested on the Main set with the current film base detection. Each got its own exposure offset, for the lowest mean brightness error, and its own saturation gain, for the same chroma ratio as the shipped conversion (the conversion's mean chroma over the reference conversion's), so none scores on being darker or more saturated. With its exposure offset set the same way, the shipped conversion scores color error 7.59 and brightness error 8.48 under the fixed preview curve the other tests use, and 7.10 and 8.13 under the Neutral curve. Frames better and worse are counted against those.

| Tested | Effect | Decision |
| --- | --- | --- |
| Apply the reference tone curve to all three channels of that frame | Chroma ratio from 0.64 to 0.96, with color error still about 10. Temperature +20 and Tint +5 then took color error from 10.1 to 6.0. That balance left the sky about 4 pinker and 4 yellower in a\* and b\*, and the sea about 2 pinker and 4 yellower, and refitting the gray curves to the reference conversion as well didn't remove it | The gap is tone and a warmer balance. The gray curves are within about 0.03 density of the reference conversion's neutrals |
| Subtracting a share of the frame's darkest light, the same in every channel. Darkest is the 0.5th percentile of green equivalent density in the measured area, bare film left out | At half: color error 7.35 and brightness error 8.26, with 19 frames better and 2 worse by color, and 12 and 10 by brightness. Under the Neutral curve: 6.95 and 7.61, with 16 and 6, and 19 and 3. The gap above the reference conversions at the 1st percentile of L\* fell from 11.6 to 5.1. In the center 70% of each scan, excluding film edges and holder, it fell from 13.2 to 7.4. The saturation gain falls from 1.25 to 1.12. At three quarters: 7.28 and 8.53. In full: 7.27 and 9.08. Percentiles from 0.1 to 2 gave color error 7.35–7.37. On one roll of four frames brightness error rose from 8.92 to 9.20 under the preview curve, and stayed level under the Neutral curve, 8.20 and 8.21 | Adopt at half, for color film, as conversion model 5: a small gain in color on most frames, and in brightness under the Neutral curve. Black and white keeps black at the film base, untested |
| Toe placed at the frame's darkest density, not at the film base | Color error 7.53 and brightness error 8.22. With the toe's amount raised from 0.3 to 0.45: 7.50 and 8.21, with 17 frames better and 4 worse by color, and 12 and 10 by brightness. Under the Neutral curve: 6.98 and 7.41, with 19 and 3, and 18 and 4 | Reject for the subtraction: less gain in color and in the shadows, though more in brightness under the Neutral curve |
| Film gamma set per frame from the frame's density range, at a quarter, half and full strength | Color error 7.74, 7.93 and 8.38, and brightness error 8.52, 8.67 and 9.23. At half, 8 frames better and 14 worse by color | Reject |
| Film gamma of 0.65 or 0.6 for every frame | Color error 7.67 and 7.77, and brightness error 8.71 and 9.14. At 0.65, 3 frames better and 19 worse by color. Under the Neutral curve 0.65 is level, at 7.13 and 8.13 | Keep 0.7 |
| What predicts how much more contrast a reference conversion has | Reference conversions have roughly 10–15% more contrast than the conversion under the Neutral curve, depending on the measure. How that relates to a frame's density range wasn't settled: the measure took in film edges and holder, and two frames swing the correlation between −0.1 and −0.6 | No per-frame contrast: the direct test above scored worse |
| The subtraction on that frame | The 1st percentile of L\* fell by 4 at half and by 10 at three quarters, and remained more than 11 units above the corresponding reference value. Color error stayed at 10.1 | That frame's look is contrast and balance, which stay with the sliders. Blacks at −100 alone leaves its 1st percentile of L\* near 6 |
| The subtraction at half as the engine does it: anchor offset 0.0777, from 0.1027, and saturation gain 1.12, against model 4 as it was | Color error 7.34 from 7.60 and brightness error 8.52 from 8.78, with 19 frames better and 3 worse by color, and 12 and 10 by brightness. Under the Neutral curve: 7.00 from 7.21 and 8.38 from 8.84, with 16 and 5, and 17 and 5. The gap above the reference conversions at the 1st percentile of L\* fell from 10.7 to 4.5. On a 0.005 grid the subtraction's best exposure offset lay 0.020 below the baseline's under the preview curve and 0.025 under the Neutral curve, with saturation gains of 1.124 and 1.116. The engine's black level and pixels matched the test's on the frame above | Anchor offset 0.0777 for color, saturation gain 1.12 |
| Light under the black point rolled off instead of clipped: from the darkest picture's light, 2k, down to 0, a parabola that meets the subtraction with the same slope. Found on two thin frames of a beach with no shadows, whose black point of 0.12, against 0.02–0.03 on other frames, put the film edge at 0, where the Blacks slider can't reach: the tone curve keeps stored 0 at black | On those frames the film edge went from 0 to 0.005 of frame white, and in Apple's rendering of one of them the edge's strip read 10 of 255 in sRGB, and 21 at Blacks +100, from 4 and 5. The picture inside the measured area didn't change but for its darkest half percent. On the Main set, with model 5's offset and gain: color error 7.34 and brightness error 8.52 before and after, and under the Neutral curve 7.00 and 8.38 before and after. Single frames moved by −0.12 to +0.04 in color. The gap above the reference conversions at the 1st percentile of L\* rose from 4.5 to 4.8 | Adopt as conversion model 7 |

The strength, exposure offset and saturation gain were chosen on the same 22 frames they are scored on. The scores here are from the film base the engine finds today on every frame; on 5 frames an earlier run had used a base from before the film base searches of model 4, which put every score about 0.05 lower and changed no decision.

### Predicting crosstalk from spectra

A forward model of the scan can predict the crosstalk correction instead of fitting it: integrate light, [sensor](https://www.gujinwei.org/research/camspec/db.html) and dye spectra to get how each dye reaches each channel, then invert that. Inputs were the measured D5100 curves, dye curves read from a published plot based on the [VISION3 50D datasheet](https://www.kodak.com/content/products-brochures/Film/VISION3_50D_5203_TI-2657_Technical-Data_EN.pdf), and a film mask fitted to the measured base colors. The scans used a CineStill CS-Lite (stated CRI 95+). Its spectrum isn't published, so the lights below are estimates.

Tested on the Main set with the current film base detection, where the fitted correction scores color error 7.55 and neutral cast 3.82. Saturation was set so each variant has the same overall chroma, because the model is about 2.9× as strong as the fitted correction and would otherwise score mostly as oversaturation. Hue errors use their own hue bins, on colored pixels only: warm, green and blue are 16.6°, 14.8° and 19.1° for the fitted correction, so they don't compare with the hue drift above.

| Tested | Effect | Decision |
| --- | --- | --- |
| Predicted correction, for the estimated lights | Color error 7.88 with a broad 5000K light (2 frames better, 19 worse), and 8.12–8.19 with white LED estimates. With no correction it is 7.76. Hue error 19.3°, 13.5° and 21.5° for the broad light, so only greens improve | Keep the fitted correction |
| Predicted correction for narrowband RGB, a light these scans didn't use | Color error 7.45 and neutral cast 3.66, better than the estimates of the real light, mainly through a weaker red row | The model's light dependence isn't supported by these scores |
| Direction and strength, against the fitted correction | Same direction at about a third of the strength (cosine 0.86). The model at half strength scores 7.65, against a median of 9.32 and a best of 7.46 for 24 random corrections of that strength | The fitted correction has a physical basis, but the model doesn't set its strength |
| Fitted correction with the model's green row | Color error 8.00 halfway and 8.42 in full, 20 frames worse | Reject |
| Fitted correction with the model's blue row, and saturation about 1.0 | Color error 7.35 and neutral cast 3.67, with 17 frames better and 1 worse. Hue error 17.3°, 11.6° and 17.9°. The change is −0.20, with a 95% range of −0.45 to +0.06 when resampling by roll, and the row was chosen on these same frames. Across other lights and dye shifts: 7.35–7.49. By eye on a contact sheet it reads marginally less saturated, with no significant difference | Don't adopt: too small to tell from zero, and not visible enough. It would need frames not used to choose it |
| Sensitivity of the prediction | The blue-from-green term is −0.88 for the base case. It moves to −0.46 with magenta dye shifted 15 nm, and −1.53 with dye side absorptions added. Lights give −0.59 to −1.24 | Not reliable enough to generate a matrix without real dye data and the light's spectrum |
| Prediction across the 28 cameras in the database, with one light | Blue-from-green from −0.41 to −2.40 (standard deviation 0.41), and red-from-green from −0.12 to −1.11 | A correction fitted to one camera may not suit others. No per-camera matrices on this evidence, and a second camera is untested: the database has no curves for our Fujifilm scans |

The sensor database is under CC BY-NC-SA, so check its terms before shipping any matrix derived from it.

### Gray curves and crosstalk across cameras

Model 7's starting curves, crosstalk correction and saturation came from 22 Main set frames made with one camera and one light. To test how well they transferred, the study added 49 Online set frames from 26 other cameras. Seven more Online set frames were scored separately and excluded from every fit because the engine misread the film base or the film lacked the usual orange mask. An ad hoc chart check used four frames from two cameras and the chart's published colors. See [Models 7 and 8 Compared](model-7-and-8.md) for the figures and examples.

Fits run on a model of the conversion's last steps that matches the engine to 1 part in 255, on about 4000 cells per frame. A fit minimizes the difference from the reference with each frame's average difference removed, so casts, which belong to the gray curves, don't steer the matrix. Cast-free color error is color error measured the same way. Final scores come from conversions by the engine itself, per pixel, under the Neutral curve, where model 7 scores color error 7.30 on the Main set and 10.23 on the Online set.

| Tested | Effect | Decision |
| --- | --- | --- |
| Model 7 across cameras, on the fitting model, which scores lower than the engine | Cast-free color error 6.90 on the Online set against 4.51 on the Main set, and color error 9.94 against 6.41, so a third of the gap is casts. No maker stands out: Canon 7.5, Fujifilm 5.6, other Nikons 5.0, Panasonic 7.4, Sony 7.8, with as much spread inside a maker as between makers. Greens drift 22° on the Online set against 10° | The gap isn't one camera's sensor |
| The D5100 correction against none, on the Online set | Cast-free 6.90 against 7.06 with saturation set again | It carries over to cameras it wasn't fitted to |
| One correction refitted on all cameras, each camera scored while left out | Cast-free 6.53 on the Online set against 6.90, better on 20 of the 27 cameras, the D5100 among them, and worse on 7. Every value stayed within a standard deviation of 0.04 as cameras were left out, and within 0.05 without any D5100 frame | One correction suits all the cameras |
| A correction per camera | Cast-free 5.88 on the frames each was fitted to, with one to five frames for most cameras and seven values to fit | Not adopted: too little data, and no sign it is needed |
| Each camera's signals mapped onto the D5100's with the color matrices in the raw files, before converting | Cast-free 6.92 against 6.90. Corrections fitted per camera spread as widely after the mapping as before, and the fitted gray curves didn't move | Not adopted. The camera dependence predicted from spectra doesn't show in these scans |
| Starting gray curves averaged over both sets, in place of the D5100 average | Fitted curves on the Online set put a neutral's blue density at 1.19 where green is 1, against 1.02 for the old start, alike for every maker. Color error 6.79 on the Main set and 9.53 on the Online set. Curves averaged from the Online set alone improved the Main set as much. Gray patches of the chart frames lost about a sixth of their chroma. 22 frames better by more than 1 and 6 worse, the worst two dominated by foliage | Adopt, as the second pass of the averaging: a third pass moves each value by under 0.02 |
| Correction and saturation refitted on the photographs and chart frames together, with the new starting curves | Color error reached 6.58 on the Main set and 9.16 on the Online set. Green hue drift fell from 17.1° to 12.1° and from 30.3° to 25.5°, respectively. 43 of 71 frames better by more than 0.5 and 8 worse. A correction fitted to the chart frames alone improved both sets of photographs, and one fitted to the photographs alone improved the chart frames, so three kinds of evidence agree | Adopt, with saturation 0.97 |
| The same, judged by eye on 105 frames, 27 of them without a reference conversion | 78 preferred with the new values, 6 with the old, 21 no preference. The new values were preferred on 7 of the 10 frames whose color error rose | Adopt as model 8 |
| Frames that got worse | Two frames scanned through window mounts, already misread, turn green with the new starting curves. On one strip holding two pictures the gray search lands on another solution and the frame turns yellow. Milder starting curves, from the first pass of the averaging, kept about 90% of the gain and halved that swing | Keep the second pass. These frames have no solid neutral line for the search to hold, which is the search's and the base detection's to fix |

### Gray curves beside the film base

On one roll of Ektar 100 in the Online set, shadows came out cyan. Neutral shadows there miss the fitted curve by 0.03–0.04 right beside the film base, red low and blue high, where one bend through the base can't follow. The other rolls show almost none of it on average. The fix tested is a step in each curve, `step · (1 − e^(−g/0.05))`, which is nearly complete at 0.15, where the fit's first bin starts. It differs from the free offset rejected earlier: the curve still goes through the base, and the step has a limit.

Unless stated otherwise, Reversal converted each frame at automatic settings. This comparison used 23 Main set frames (the previous 22 plus one) and the same 49 Online set frames. The scoring area was checked by eye for each picture and differs from the earlier tests. Model 8 scored 5.24 on the Main set and 8.44 on the Online set.

| Tested | Effect | Decision |
| --- | --- | --- |
| A step either way, in measured areas drawn by hand | 6.34 on the Main set against 5.34, with 18 of 23 worse, and 7.98 on the Online set against 8.47 | Reject |
| One way per layer, red down and blue up, at most 0.04 | 5.28 and 7.84. On a scan made with light filtered against the orange mask, color error rose from 11.4 to 18.6: fitted from the first round, the step changed which pixels counted as gray | Keep the direction and the limit |
| The same, fitted only in the last two of the five search rounds | 5.29 and 7.87, and that scan back at 11.3. In the last three rounds or the last one alone, about the same | Adopt |
| Judged by eye against model 8, on the 60 of 112 frames that visibly changed, 20 of them without a reference | 27 preferred with the step, 4 without, 29 no preference. Without a reference, 12, 2 and 6 | Adopt as model 9 |
| Red curve at the base, on 131 frames | It fell below 0 on 7 of them, so it had no inverse there. On the worst, the deepest shadows broke into speckles at full size, with 43% more grain in a\*, and 29% more on another | Require a slope at the base |
| Least slope at the base of 0.1, 0.2 and 0.3, against none | 7.96, 8.00 and 8.05 against 7.87. Grain on the two frames above up by 10% and 23%, 5% and 15%, 1% and 8%. In the two worst spots on the first, fine red–green detail is up by 44–48%, 30–33% and 17–19%, against 88–108% without a least slope: much weaker, not gone | Adopt 0.2. It visibly moves 8 of the 112 frames from what was judged, all toward model 8 |
| Wider steps, complete at 0.2–0.3 instead of 0.15, with limits of 0.04–0.06 and the slope at 0.2 or 0.3 | 8.01–8.07 in drawn areas, against 8.06 | Keep 0.15: the least slope decides the score, not the shape |
| Four frames of a color chart, in drawn areas | Mean color error 10.02 and 10.05. Tint of the gray patches from 5.67 to 5.40 | No harm to colors outside the shadows |

With the final gray curves and the previous decoder, color error is 5.29 on the Main set and 8.00 on the Online set. On the Online set 13 frames are better by more than 0.5 and 4 worse, the worst by 1.3. The Ektar roll goes from 13.03 to 10.92 and the other 43 frames from 7.81 to 7.59. One Main set frame gets worse by 2.5, where a dark wall turns olive, and was still preferred by eye. The direction and limits were chosen after seeing these frames, so the scores are optimistic, and another roll of Ektar would be the test that counts.

Solving the step for every pixel made a conversion of a 61-megapixel scan half as long again. A table per frame brings that down to about 5%.

### Measured area

| Tested | Effect | Decision |
| --- | --- | --- |
| Whole scan | A black holder edge landed on the white point | Reject |
| Frame detection and holder detection | Holder detection reached color error 7.79 and brightness error 8.79, no better than a plain centered cut | Remove both |
| Centered area from 95% to 70% | Color error from 7.83 to 7.47. Brightness error 11.09 at 95%, where the area takes in holders, falling to 8.48 at 80% and 8.59 at 70%. At 85%: 7.63 and 8.69, with the lowest neutral cast, 3.77 | 85%, adjustable, with drawing by hand as the fallback |

### Leaving the holder out of the measuring

The first holder test above used only the Main set frames, where 85% already clears the holder. A second camera, with square frames inside a 3:2 scan, keeps the holder inside any area wide enough to hold the frame. Blocked light reads near black in the scan, so it took the white point: 7 of 12 frames opened far too dark, with exposure anchors of 1.45–1.87 against 0.58–0.97 at a 55% area. Those 12 frames have no reference conversions, so 55% is a comparison and not a target.

| Tested | Effect | Decision |
| --- | --- | --- |
| Tighter area on the second camera | Every frame settled by 55%. At 60%, 3 frames were still off | Too tight a default for frames that fill their scan |
| Dense cells connected to the scan's edge, against every dense pixel | Exposure gap from the 55% result: from a mean of 0.45 and a worst of 1.02 to a mean of about 0.05 and a worst of 0.13. A plain density limit behaved about the same on these frames, but also takes dense picture inside the frame | Connected to the edge |
| Density limit of 1.0, 1.2, 1.4 and 1.6 | 1.0 took real picture on 2 frames, growing the mask from 6.6% to 15.9% and from 0% to 7.8% of the scan. 1.6 left the anchor 0.22 off on 1 frame | 1.2 |
| Margin around the holder, from 0 to 80 analysis pixels | Without one, the holder's soft edge misled the gray fit: 18.7 ΔE from the 55% result on 1 frame and 3.9 on another. At 10 to 40 pixels, about 0.6 and 1.0–1.5 | 20 on a 1,508-pixel side, as a share of the long side |
| Masks on 44 frames, judged by eye at contact-sheet size, with no hand-labeled pixels | No holder missed and no main picture taken. 3 frames lost up to 0.2% of the scan on a neighboring frame at the edge, with no change in exposure. No mask reached the central 50% | Use by default. If dense cells reach the center, they aren't treated as holder |
| Reference frames at each area, without and with the mask | At 85%, color error, brightness error and neutral cast didn't change (7.55, 8.67, 3.82). At 100%, 8.86, 16.80, 3.59 became 7.75, 8.76, 4.08. At 95%, 7.71, 10.92, 3.89 became 7.73, 8.81, 4.02 | Keep 85% as the default |

The settings were chosen on these same frames, and the holders tested are opaque. A translucent holder or one that doesn't reach the scan's edge won't be found. A picture with dense areas touching the edge, as on a scan filled edge to edge, can lose them from the measuring. That's why the mask shows in Show areas, and a drawn area replaces it.

### Saturation

This ad hoc test used 8 reference conversions of a single film stock.

| Tested | Effect | Decision |
| --- | --- | --- |
| Linear saturation after inversion, against the same correction in density | Color error from 8.66 in density to 7.77 in linear. A calibrated 3×3 matrix is untested | Linear, after inversion |

### Channel balance for the demosaic

A demosaic takes detail in one channel as a guide to the others, and on color negatives the orange mask leaves the channels far apart. The question is whether multiplying them so that the film base is gray, and dividing that out after the demosaic, gives a better conversion. A first test, on 8 scans of one film stock, measured fine color noise down 6.9% and fine brightness detail down 3.2%, saw practically no difference in crops and rejected it. It had no X-Trans scans and nothing to tell true detail from false.

The ad hoc decoder test used 131 scans: 94 color ones from Bayer sensors, 18 color ones from X-Trans sensors, 16 black and white, and 3 of misprocessed film, left out of the medians. The known truth is each scan's own mosaic averaged over whole blocks of its pattern (4 by 4, or 6 by 6 for X-Trans), a small picture that no demosaic has touched. Put back on the mosaic, decoded and converted, it shows each decode's error in L\*a\*b\*, before anything is clipped to sRGB. It's sharper per pixel than most scans, so its percentages overstate the gain on a real one. "Fine" is what a 9 by 9 pixel mean leaves. Changes are medians against no balance.

| Tested | Effect | Decision |
| --- | --- | --- |
| Film base gray, known truth | Error in color down 26% on Bayer and 56% on X-Trans, no scan worse. In brightness down 19% and 42%, with 4 of 94 Bayer scans worse, by 3–11%, and down 26% on black and white. With shot and read noise added, 25% and 53%, and 18% and 34% | Adopt |
| Fine brightness detail, known truth | Without balance it's too strong on 74 of 94 Bayer scans, and off by 4.5%. With it, off by 1.4%, though farther off than before on 16. X-Trans is off by 1.1% either way | Most of what the first test counted as lost detail was false |
| The camera's own white balance instead | Error in color down 24% and 37%, in brightness 24% and 37%, but true fine detail about 4% weaker, and color up to 15% worse on 2 scans | Reject |
| The picture's median gray instead, on an earlier version of the truth | Behind the film base, with 25 Bayer scans worse in brightness | Reject |
| Finding the base: from a first full decode, or from the mosaic averaged over blocks | The gains from the mosaic differ by 0.09% (median) and 0.9% (90th percentile). Two scans differ by more than 5%. On one of them the decode had taken bare light for film base, and the mosaic's reading matches the rest of the roll. On 81 more scans, 0.06% and 0.5% | The mosaic, which adds about a seventh to a decode, where decoding twice doubles it |
| Gains that are off, on 12 scans | At 10% and 25% off, almost as good as exact ones. At 60%, error in color still down 14% on Bayer and 45% on X-Trans. The wrong way round, up 57% and 120%. At 4 on red and 1/4 on blue, 2.7 times the error | Limit them to 1/4–4. The scans need 0.6–3.3 |
| As built, on real scans | Fine color down 9% on Bayer and 36% on X-Trans, no scan worse. Fine brightness down 3% and up 2%, and down 5% on black and white. Color error 5.29 and 5.34 on 23 Main set frames, 8.00 and 8.02 on 49 Online set frames. The same film type on all 131 | Adopt |
| Previews, before and after | 10 of 131 move by more than 1 ΔE2000, the most by 10, where the bare light above is no longer taken for film base, and by 3.4 otherwise. On all 10 the base detection settled on another patch of film, though the scan had hardly changed | Accept. The detection's sensitivity to such small changes isn't new |
| Samples above the sensor's white | 43 of 131 scans have them, by up to 3.4%, in light that no film held back. On 13 it's in a channel that the balance scales down, where they're cut to white after the demosaic instead of before, and can brighten the pixels beside them. Those with a darker neighbor are 0.03% of a scan's pixels at most | Accept. LibRaw offers no way to cut them first |
| A multiple exposure of some cameras, on a synthetic file | LibRaw takes it as white balanced and divides the gains by the camera's white balance. Before the balance, that clipped a green of 0.5 to white | Undo the multipliers LibRaw used, not the ones it was asked for. Levels then come out as recorded |
| Time | With the apps' LibRaw, a decode from 1.26 to 1.44 s at 61 megapixels and from 0.47 to 0.53 s at 16. A whole conversion of the larger one takes 2.6 s in place of 2.4 s. Its peak memory is the same on Bayer and 9% higher on X-Trans | Accept |

A separate comparison of 38 Main set color frames measured the distance between models 8 and 9 directly, without reference conversions. The median distance in a\*b\* was 0.49, with 9 frames over 1. Two of those 9 had no step in either curve. In both, the base reading moved to another patch after the decoder change. [Models 8 and 9 Compared](model-8-and-9.md) gives the method and examples.

A saved film base match is a measurement in the decoder's RGB channels. On a synthetic Nikon multiple exposure, a match from model 8 gave a neutral patch linear RGB (0.0375, 0.1559, 0.0575) after the change. Measuring the same base again gave (0.1210, 0.1195, 0.1202). Changing the gray curves alone did not produce that cast. Track the compatibility of matched bases separately from the conversion model and save the inputs needed to repeat a measurement.

### Black and white

Black and white negatives carry one silver image, which blocks every color about equally, so the color model's gray curves, crosstalk and saturation have nothing to correct. The conversion keeps density above base per channel and averages the channels into one density, weighted by the light each gets through the base: shot noise in density falls as the signal grows, so this weighs each channel by the inverse of its noise. Toe, exposure anchor and γ are shared with color. There are no black and white reference conversions, so the conversion was checked by eye on 6 frames from 6 rolls and two cameras, including Ilford HP5 Plus and FP4 Plus. In Apple's raw engine, the DNG opened gray and matched the app's preview.

Film type detection was tested on 220 scans: 160 black and white and 60 color, from a Nikon D5100 and a Fujifilm camera. Color includes several stocks, CineStill 400D, and a misprocessed roll with weak color. Every frame's type was confirmed by eye where the base color didn't settle it. The scores below are on the measured area, as density above base.

| Tested | Effect | Decision |
| --- | --- | --- |
| Base color, red against blue | On one light, black and white 0.62–0.72 and color 1.14–2.16. It depends on the light and white balance, and misread a color frame whose base detection landed on bare light | Reject |
| Spread around the frame's own gray curve, per analysis pixel (90th percentile) | Black and white reached 0.027 from grain and noise, color started at 0.025 | Reject: they overlap |
| The same on cells of 4 by 4 analysis pixels | Black and white 0.004–0.011, color 0.0197–0.18. The lowest color frames are near-gray scenes | Keep, below 0.02 |
| Slope of red against green density along that curve | Black and white 1.000–1.024 on both cameras, color 0.67–0.93, also on the near-gray scenes | Keep, within 0.05 of 1 |
| Both together | All 220 frames right. Spread alone would have taken a near-gray color frame, at 0.0197, for black and white | Adopt |
| Density bins from the base up, as for the gray curves | A black and white frame filling the scan, with no clear film, had its base guessed from the picture, so half its cells sat below it, and too few bins remained to tell | Bins reach 1.0 below the base: on black and white a guessed base moves every channel alike |

A frame needs 6 filled density bins, or it stays color. Both limits were chosen on these frames, and no frames were held out to check them.

The color conversion is unchanged: DNG pixels stayed byte-identical on two files, one from each camera.

## Technical solutions

### Raw decoding

| Option | Pros | Cons | Outcome |
| --- | --- | --- | --- |
| [LibRaw](https://www.libraw.org/), [LGPL 2.1 or CDDL 1.0](https://third-party-mirror.googlesource.com/libraw/+/refs/heads/master/LICENSE) | Reads 1,000+ cameras and DNG; gives levels and matrices | New cameras need LibRaw updates | Chosen, under the CDDL in every build; see [License](#license) |
| [Adobe DNG SDK](https://www.adobe.com/si/support/downloads/dng/dng_sdk.html), 1.7.1 build 2611 | Every DNG feature, including JPEG XL | Reads DNG only; terms [not stated on the download page](https://community.adobe.com/questions-563/adobe-dng-sdk-terms-of-use-licensing-182173) | Rejected |
| [Adobe DNG Converter](https://www.adobe.com/si/support/downloads/dng/dng_sdk.html) | Adobe's camera coverage, with a command line | Separate install, macOS and Windows only | Fallback for users with unsupported cameras |
| Convert in a raw editor first | No work for us | Extra manual step | Rejected |
| rawler from [DNGLab](https://github.com/dnglab/dnglab) | Pure Rust, LGPL-2.1 | Self-described alpha, unstable API, may panic on bad input | Rejected |

We also decided against our own raw-to-DNG step, since it adds nothing to the inversion.

Building LibRaw without OpenMP, lcms and libjpeg kept DNGs byte-identical on three test files. The cost is that DNGs with lossy JPEG compression can't be read.

An engine for Apple Silicon can be built on an Intel Mac. Built that way under emulation, it wrote DNGs byte-identical to those of one built on Apple Silicon, on four scans, and so did one built with the macOS 26.5 SDK in place of 27.2. An engine for Intel doesn't match them: 0.1 to 2.9% of the values differ, by at most 0.03 of 65,535 on average over a frame, but by up to 3,269 in single pixels. So CI builds the apps on Intel runners, and `packaging/macos/local-check.sh` is there to run the tests on an Apple Silicon Mac.

### Output encoding

| Question | Options | Outcome and why |
| --- | --- | --- |
| Sample format | 16-bit integer, float16, float32 | 16-bit integer: float16 with Deflate works in Adobe apps but fails in Apple's engine |
| Color space | Camera native, linear Rec.2020, linear ProPhoto | Linear Rec.2020: ProPhoto rendered identically in Lightroom Classic, Lightroom mobile and Apple Photos, so we kept the real-color standard |
| Reference | Scene-linear, print-referred | Scene-linear: raw tools behave as on a digital photo, with the most headroom. Print-referred gets double contrast from the editor's base curve |
| Where the look lives | Baked in, profile tone curve, left to the user | Profile tone curve: Apple Photos applies only the main profile, so it must be the chosen look |
| Compression | Lossless JPEG, [JPEG XL](https://forum.dxo.com/t/compressed-dng-brought-to-pl9-but-with-a-bug/54494/38) | Lossless JPEG, read everywhere; JPEG XL is well supported mainly for LinearRaw and isn't built |
| Writer | Adobe DNG SDK, rawler, our own | Our own minimal writer: it needs only LinearRaw and a few tags |
| Black and white | Three equal channels, one channel | Three equal channels in linear Rec.2020, the file every editor already opens. One channel would be about a third of the size, and editors would treat it as a monochrome camera's, but it's untested in Photos and Lightroom. Apple's engine renders the three-channel file gray under the black and white profiles |
| Original in the file | Embedded, left out | Left out: [embedding it is why Denoise DNGs reach about 4× a raw](https://community.adobe.com/t5/lightroom-classic-discussions/why-are-dng-files-produced-bt-denoise-ai-6-times-larger-than-the-orignal/m-p/13748097), against [2–3× for linear DNGs generally](https://lifeafterphotoshop.com/lightroom-now-supports-apple-iphone-13-proraw-dngs-directly/) |

ProRAW is [a linear DNG, demosaiced before Lightroom sees it](https://lifeafterphotoshop.com/lightroom-now-supports-apple-iphone-13-proraw-dngs-directly/), which is the precedent for this file type.

### How the DNG behaves in editors

Hand-made positive DNGs from D5100 samples settled the format. Editors beyond Adobe's and Photos were checked later, with the app's own DNGs. Capture One wasn't checked.

| Tested | Effect | Decision |
| --- | --- | --- |
| 16-bit integer with about 2.3 stops of headroom | Works in Lightroom Classic, Lightroom mobile and Apple Photos, and Highlights and Exposure recover the headroom, except Exposure in Photos (below) | Keep |
| Float16 with Deflate | Works in Adobe apps, fails in Photos and Finder | Reject |
| Several embedded profiles | Lightroom Classic and mobile list all three; in Classic, only the Profile browser shows them. Photos shows no choice but applies the main profile's curve | Embed all three, with the chosen one as main |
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
| Editors beyond Adobe's and Photos, each with its defaults, on a color crop of a D5100 frame and a B&W crop of an X-Trans frame, read as the mean and median of the 8-bit picture | The preview stored in the DNG reads 113 and 104 for color, and 154 and 172 for B&W. RawTherapee 5.10 reads 112 and 105, and 153 and 170: its default profile fits a tone curve to the stored preview, and its neutral profile reads 61 and 54. Preview on a Mac reads 109 and 101 for color, but 115 and 129 for B&W. Affinity reads 72 and 58, and 112 and 125, within 2 of that with its own raw engine and with Apple's. darktable 4.6.1 reads 54 and 47, and 79 and 88. Affinity's and darktable's color readings are near RawTherapee's without a curve, which fits renderings that leave the profile's curve out; neither was looked into further | List them in the spec's compatibility table. Open: why the B&W frame opens darker in Preview than its stored preview, and how these readings compare with Camera Raw, which wasn't run on these frames |
| `boostShadow` in Apple's raw engine | Its default of 0.9 lowers deep shadows slightly, and no tag controlling it was found | Leave it |
| Exposure edits in Apple Photos, on gray ramps and a frame with sun patches, rendered through Photos' own edit pipeline | Editing a raw adds a raw adjustment, and Photos then applies Exposure through a tone curve rebuilt from the main profile's curve at stored 0.2, 0.5 and 0.8. Neutral reads 0.68, 0.94 and 0.99 there, a Nikon raw about 0.43, 0.80 and 0.96. At +0.15 the frame's clipped share rose from 2.5% to 7.0%, against 3.3% without the raw adjustment, and saturated colors near white turned white. A camera NEF with a heavy highlight shows the same artifact in Photos | A limitation of Photos' raw editing, not of the file. The spec gives the workaround |
| Giving Photos camera-like samples, by storing frame white higher or with BaselineExposure +1 and a remapped curve | Photos' edits then follow its unedited rendering, but data above about 2.5–3 times frame white clips, in the file or by default in Apple's engine. On the same frame, the sunlit patches clipped. Clipping in Photos' edits stayed at 6.9% | Reject: it gives up headroom in every editor |
| The scan's date, exposure and focal length as EXIF, and its file name as OriginalRawFileName | exiftool reads them back as written and its validation reports nothing new. RawTherapee 5.10 and darktable 4.6.1 render the same pixels with and without them. Preview on a Mac opens a B&W frame at the same brightness with and without them, and lists the dates, exposure time, f-number, ISO and focal length; Affinity shows ISO, f-number, focal length and exposure time | Keep |
| Which date LibRaw reads, and how | It keeps one time per file, made with `mktime` from the last of a TIFF-based raw's DateTime, DateTimeOriginal and DateTimeDigitized that it reads: a NEF whose DateTimeOriginal was edited kept its camera date. Read back with `localtime_r`, a date gave the same DNG under UTC, Los Angeles and Auckland, except 02:30 on the day Los Angeles skips that hour, which came out 03:30 there. A Canon CRW's time is stored as seconds and not through `mktime`, by LibRaw's source; no CRW was at hand | Write the date as read. Leave a CRW's out. Say in the spec that the skipped hour is an hour off |

### Language

| Option | Pros | Cons | Outcome |
| --- | --- | --- | --- |
| Rust | Memory-safe parsing of untrusted files; easy distribution | LibRaw is C++, so it needs FFI | Chosen |
| C++ | LibRaw and the DNG SDK link directly | Parser memory-safety burden | Rejected |

### Speed and file size

The pipeline is per-pixel and runs in plain Rust. GPU work remains an untried option.

| Tested | Effect | Decision |
| --- | --- | --- |
| Pixel work on all cores | A preview from 65 ms to 17 ms, a DNG from 1.1 s to 0.8 s, byte-identical to the earlier build on one NEF | Keep |
| Compressing the DNG's tiles on all cores, a row of tiles at a time, so only that row's compressed tiles are held beside the file | On 4 cores with the apps' LibRaw, a 16-megapixel save from 2.7 s to 2.2 s and a 45-megapixel one from 7.0 s to 6.1 s. Sixteen conversions of eleven scans, covering straighten, crop, mirror, a quarter turn and both compressions, are byte-identical to the build before | Keep |
| Straightening on all cores: each pixel reads only the scan, so the split doesn't change it | On 4 cores with the apps' LibRaw, a straightened 16-megapixel save from 2.75 s to 2.45 s and a 45-megapixel one from 7.0 s to 6.3 s. The same sixteen conversions are byte-identical to the build before | Keep |
| Straightening with a Catmull-Rom cubic over the 4 by 4 pixels around each point, held within the nearest 2 by 2, in place of a blend of the nearest 2 by 2 | On a 16-megapixel scan turned 1.5°, the positive keeps 84 to 89% of its pixel-to-pixel detail and grain, against 69 to 78%, and twigs at 400% are visibly crisper. Holding the result within the nearest pixels costs under 1% of that, and leaves no overshoot at a hard edge. A save takes 0.1 s more at 16 megapixels and 0.2 s more at 45 | Keep |
| One pass of the X-Trans demosaic in place of three, on three 24-megapixel RAFs: two color negatives and one black and white | On 4 cores with the apps' LibRaw, a save from 16.5 s to 8.3 s. In the picture the positives differ by a fifth to a third of the pixel-to-pixel grain in each channel, and crops at 400% look the same. The film base moves by under 0.2% and the gray curves' slopes by about 0.001. On synthetic ripples the mean error rises from 0.0413 to 0.0419 | One pass for X-Trans. Bayer sensors keep AHD, and their conversions are byte-identical |
| Decoding frames in parallel, with an OpenMP build of LibRaw | Twelve frames took 162 s, against 4.4 s with the development build and 6.1 s with the app's, each decoding one frame at a time | One decode at a time; the plain LibRaw we link isn't thread-safe either |
| File size with lossless JPEG | About 62–64 MB for a 16 MP D5100 scan, on two frames. Other sizes and JPEG XL weren't measured | No change |
| Reading the folder once per request, where listing the frames read it again for each frame | With 500 frames, the frame list from 0.2 s to 3 ms, and finding the DNGs of all 500 from 0.39 s to 7 ms, with the same answers | Keep |
| Showing the preview a camera embeds in its scan, for a frame in the list that has no positive yet | Twelve sample scans each gave one in 3 to 131 ms, turned the way the scan decodes, where decoding a scan takes seconds. It shows the negative, and a DNG that another app rendered shows that rendering | Keep, until the frame is opened or saved |

### Memory of a save

A phone gives an app a few gigabytes at most, and a full scan is 12 bytes a pixel as 32-bit float RGB: 193 MB at 16 megapixels, 730 MB at 61. Saving one 16-megapixel frame held 1,150 MB at its peak, measured as the process's peak memory footprint on a Mac. It kept the scan, a straightened copy, a cropped copy and a rotated copy at once, even when none of the three changed anything, then a 16-bit copy of the whole positive for the DNG.

| Tested | Effect | Decision |
| --- | --- | --- |
| Converting in the scan's own memory: straightening, cropping, mirroring and a half turn copy nothing when they have nothing to do, and crop, mirror and half turn work in place | One image where there were four. A quarter turn and a straighten still need a second image while they run | Keep |
| Storing samples a strip or a tile at a time, in place of a 16-bit copy of the image | 6 bytes a pixel less | Keep |
| Closing LibRaw before making the float image from its output | Its working buffers, about 10 bytes a pixel, are gone before ours is made | Keep |
| Asking once for the room the DNG's bytes need | 60 MB less at 16 megapixels: no doubling and copying as the file grows | Keep |
| Asking Apple's allocator to hand freed blocks back (`malloc_zone_pressure_relief`) | No effect on the peak | Dropped |

Together: 1,150 MB to 533 MB for a 16-megapixel frame, and 1,803 MB to 1,204 MB for a 24-megapixel X-Trans frame with a quarter turn. Eight conversions of a DNG, a NEF and a RAF, covering every turn, mirror, straighten, crop and both compressions, are byte-identical to the build before. A save takes the same time.

About half of what remains is memory already freed that macOS's allocator keeps for reuse. With that cache off (`MallocLargeCache=0`) the same saves peak at 280 MB and 626 MB, close to what the conversion holds at once: 18 bytes a pixel while decoding, 24 with a quarter turn. iOS keeps such a cache too. On an iPad Air (M3, iOS 27.2) the same 16-megapixel frame with a quarter turn peaked at 704 MB, and saving a roll of 138 frames peaked at 681 MB; opening a frame peaked at 505 MB. The app held 414 MB as the roll's save ended, 289 MB three seconds later and 36 MB after ten, with nothing asked of the allocator, and asking it then freed nothing more. That iPad allows an app about 5.1 GB.

An iPhone 16 Pro Max (iOS 27.0.1) allows about 3.4 GB. Each frame below was opened, turned a quarter and saved in a run of its own. There's no camera file above 24 megapixels at hand, so the two largest are uncompressed Bayer DNGs written for the test, which show what the conversion holds at that size and not what a camera's own format costs to decode.

| Frame | Peak after opening | Peak after saving |
| --- | --- | --- |
| 16 megapixels, NEF | 513 MB | 719 MB |
| 24 megapixels, X-Trans RAF | 823 MB | 1,068 MB |
| 45 megapixels, written DNG | 1,368 MB | 1,381 MB |
| 60 megapixels, written DNG | 1,806 MB | 1,854 MB |

So a 60-megapixel frame fits there with 1.5 GB to spare, and above 24 megapixels opening a frame costs as much as saving it. After a large save the app can hold up to 1.1 GB for more than a minute: freed memory that neither the allocator gives back when asked nor the engine holds in its cache. It's reused, not added to. Saves of 45, 60, 60, 45 and 16 megapixels in a row peaked at 2,093 MB, 240 MB above the largest alone, and the app was at 23 MB within a minute of the last. Phones with less memory are still to measure.

### Threads and saving off screen on iOS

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

So the slowdown is how iOS treats an app that's off screen, and the app can't change it by ranking its threads. Returning to the app brings back full speed at once.

### License

The aim was a program that stays open source and can be published and sold in app stores. Reversal has one copyright holder and no code ported from other programs, so it could change license.

| Option | Pros | Cons | Outcome |
| --- | --- | --- | --- |
| GPL with added permissions | The whole program stays open | Anyone passing it on can remove an added permission (GPL section 7), and LibRaw's LGPL option asks that users can relink it, which is hard to offer through an app store | Rejected |
| [MPL 2.0](https://www.mozilla.org/en-US/MPL/2.0/) | Changes to existing files stay open. Section 3.2 lets the executable go under different terms as long as recipients' source rights stay intact. No conflict with LibRaw under the [CDDL 1.0](https://opensource.org/license/cddl-1-0), whose section 3.5 says much the same | New files in a fork may be closed | Chosen |
| Permissive licenses | Fewest conditions on distribution | Improvements can be closed entirely | Rejected |
| Source-available | Full control over selling it | Not open source | Rejected |

There's App Store precedent for the MPL: [VLC for iOS returned in 2013](https://www.videolan.org/press/ios2out.html) with the MPL 2.0 as the license for that distribution, and [Firefox for iOS](https://github.com/mozilla-mobile/firefox-ios/blob/main/LICENSE) is under it.

The effect is on licenses and notices only: LibRaw's version and build options stay the same, the source of LibRaw and the crates stays attached to each release, as CDDL section 3.1 and MPL section 3.2 require, and DNGs stayed byte-identical on three test files.

## Sources

### Patents

- [US6160634: neutral estimation and gradation balance](https://patents.google.com/patent/US6160634)
- [US6081343: per-film balance tables](https://patents.google.com/patent/US6081343)
- [EP0612183B1: density-dependent gray balance](https://patents.google.com/patent/EP0612183B1/de)
- [US6233069: printing density, toe and scene balance](https://patents.google.com/patent/US6233069)
- [US6204940B1: inversion and shared inverse-S](https://patents.google.com/patent/US6204940B1)
- [US5724456: brightness from textured areas of the scene](https://patents.google.com/patent/US5724456)

### Color science

- [Wikipedia: Cineon](https://en.wikipedia.org/wiki/Cineon)
- [Camera spectral sensitivity database](https://www.gujinwei.org/research/camspec/db.html)
- [Kodak VISION3 50D technical data](https://www.kodak.com/content/products-brochures/Film/VISION3_50D_5203_TI-2657_Technical-Data_EN.pdf)

### DNG and raw decoding

- [Adobe DNG downloads: spec 1.7.1, DNG SDK 1.7.1 build 2611, command-line spec, patent license](https://www.adobe.com/si/support/downloads/dng/dng_sdk.html)
- [Adobe Community: DNG SDK terms of use](https://community.adobe.com/questions-563/adobe-dng-sdk-terms-of-use-licensing-182173)
- [Adobe Community: why Denoise DNGs are so large](https://community.adobe.com/t5/lightroom-classic-discussions/why-are-dng-files-produced-bt-denoise-ai-6-times-larger-than-the-orignal/m-p/13748097)
- [Life After Photoshop: Lightroom and iPhone ProRAW linear DNGs](https://lifeafterphotoshop.com/lightroom-now-supports-apple-iphone-13-proraw-dngs-directly/)
- [DxO forum: DNG 1.7 JPEG XL support across editors](https://forum.dxo.com/t/compressed-dng-brought-to-pl9-but-with-a-bug/54494/38)
- [LibRaw](https://www.libraw.org/) and its [license (LGPL 2.1 / CDDL 1.0)](https://third-party-mirror.googlesource.com/libraw/+/refs/heads/master/LICENSE)
- [DNGLab / rawler on GitHub](https://github.com/dnglab/dnglab)

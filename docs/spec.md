# Reversal: Product Spec

> **Working draft.** This document may change.

Reversal turns a camera scan of a film negative into a positive raw file that edits like a normal photo. This spec describes what the product does and why. [Conversion Method](conversion-method.md) gives the steps and formulas. The [Decision Log](decision-log.md) covers the choices, tests and alternatives.

## Product

Reversal bakes the inversion into the pixels but keeps them linear, high-bit and raw-editable, so every raw tool treats the file as an ordinary positive photo. Sliders go the right way, and nothing extra needs to be installed to see it correctly.

It is for photographers who scan negatives with a camera and edit in a raw editor.

| Product rule | What it means |
| --- | --- |
| A positive raw file | The result is a DNG, not a look stacked on a negative or a rendered TIFF or JPEG |
| Film science, not stacked curves | Inversion works in density, with the film base removed exactly |
| Automatic first | An untouched frame gets a full conversion; every control starts at 0 |
| Non-destructive | Source scans are never overwritten |

It ships as four surfaces over one engine: a self-hosted CLI, a local web UI, a Mac app and an iOS app for iPhone and iPad. It converts color and black and white negatives. Editor plugins, extensions and slide film are out of scope.

## Input

Reversal reads camera raw and DNG files directly through LibRaw and works in the camera's native RGB. It has no separate raw-to-DNG step.

A negative scan is not a scene: it is three dye layers measured through a backlight, so the camera acts as a crude densitometer. That is why the camera's color profile is never applied to the negative.

| Parameter | Decision |
| --- | --- |
| Formats | NEF, NRW, CR2, CR3, ARW, RAF, RW2, ORF, PEF, SRW, DNG |
| Decoding | Linear camera RGB, 16-bit, AHD demosaic (one pass of the Markesteijn method for X-Trans sensors), gamma 1 |
| Applied by the decoder | Nothing that renders color: no camera matrix, no auto brightness, highlights clipped. For Bayer and X-Trans mosaics, the decoder temporarily balances the channels at the film base |
| Levels | The same scale for every frame of a roll, so frames stay comparable |
| Unsupported camera | The user converts to DNG first with Adobe DNG Converter |

## Output file

The output is a 16-bit, scene-linear LinearRaw DNG in linear Rec.2020, with lossless compression and no embedded original. A 16 MP scan comes to about 62–64 MB.

| Element | Value | Why |
| --- | --- | --- |
| Photometric interpretation | LinearRaw, 3 samples per pixel | Already demosaiced, so raw tools skip their demosaic |
| Sample format | 16-bit integer | Widest reader support |
| Pixel values | Scene-linear positive | Exposure, white balance and curves behave as on a digital photo |
| Color space | Linear Rec.2020, described by the file's color matrices | Takes the camera out of the equation |
| Camera model | "Reversal Positive", with embedded profiles | No external profile needed |
| Highlight headroom | Frame white stored about 2.3 stops under full scale, with every profile curve lifting it back and rolling off the rest | Raw tools can recover highlights above frame white |
| White balance | AsShotNeutral 1, 1, 1; `crs:WhiteBalance="As Shot"` | The white balance slider starts neutral |
| Profiles | Reversal Neutral, Flat and Hard, or their B&W versions; the chosen one is the main profile | Editors can switch, and Apple Photos applies only the main profile |
| Black point | DefaultBlackRender set to None | Renderers subtract no black level of their own, so the curve decides |
| Compression | Lossless JPEG, tiled at 256 px; uncompressed as an option | Read everywhere |
| Geometry | Applied to the pixels; orientation tag stays normal | Nothing depends on a reader honoring crops or rotation |
| Crop | Entire scan unless the user crops | Keeps rebate and holder by default |
| Previews | 256 px thumbnail, 1024 px sRGB JPEG | Fast browsing |
| Metadata | Source file name and active conversion settings in XMP | The conversion can be repeated |
| Scan data | The scan's date, shutter time, aperture, ISO and focal length in EXIF, and its file name in OriginalRawFileName | Positives sort and search like their scans |

### Exposure and profiles

BaselineExposure is 0 for every look, and no profile has an exposure offset. Each curve maps the whole stored range to the display and carries the highlight roll-off itself, because renderers treat data above display white differently. Curves have 1024 evenly spaced samples and run from (0, 0) to (1, 1), because Apple's engine misreads or replaces anything else. Tone sliders change only the profile curves, so the stored image keeps everything.

### File locations

| Item | Web UI and Mac app | CLI |
| --- | --- | --- |
| DNG | `positives/<name>-positive.dng` in the scans folder | `<name>-positive.dng` next to the input, or `-o` |
| A frame's current settings | `positives/<file>.reversal.json` | None |
| Invalid settings before replacement | `positives/<file>.reversal.json.bak`, then `.bak.1`, `.bak.2` and so on | None |
| Settings used for the saved DNG | `positives/<file>.reversal.in-dng.json` | None |
| Frames a running save hasn't reached | `positives/.reversal-saving.json`, removed when the save ends | None |

The CLI refuses to overwrite a source file or to write two inputs to one output.

### Compatibility

The DNG opens correctly in Lightroom Classic, Lightroom mobile, Camera Raw and Apple Photos. Camera Raw is the reference for how a file should look, and Apple Photos now opens close to it, with a slight shift left.

Other editors open the file too. They differ in what they do with the profile's tone curve, which is where the look lives:

| Editor | How a DNG opens |
| --- | --- |
| Preview on a Mac | A color frame opens like the preview stored in the DNG, slightly darker. The one B&W frame checked opened clearly darker than its stored preview, which isn't explained yet |
| RawTherapee | Like the stored preview, because its default profile fits a tone curve to that preview |
| Affinity | Darker than the stored preview, with either of its raw engines, as a rendering without the profile's curve would be |
| darktable | Darker still, likewise |

An editor that doesn't apply the profile's curve shows the DNG without what the curve holds: the look, the tone sliders and the highlight roll-off. The pixels are all there, with exposure and color as set in Reversal, so the editor's own exposure and curves take the curve's place.

In Apple Photos, raising Exposure or curves can clip highlights sooner than in Camera Raw. Photos rebuilds its editing curve from three samples of the profile curve. Saturated colors near white can turn white. This also happens with camera raw files, but Reversal's highlight roll-off makes it visible sooner. For frames with bright highlights, set exposure in Reversal or edit in Camera Raw or Lightroom.

## Conversion science

Film records exposure as optical density. Measuring density relative to clear film compensates for the orange mask in a color negative and the base tint in a black and white negative. The output is a scene-linear positive.

### Pipeline

[Models 8 and 9 Compared](model-8-and-9.md) shows how the decoder and gray curves affect the same pictures.

1. **Decode.** Raw file to linear camera RGB. The orange mask leaves the channels far apart. On Bayer and X-Trans scans the decoder estimates the film base from the mosaic and balances the channels there so detail in one guides interpolation in the others. It then removes the gains LibRaw applied. This first reading is automatic even when the user has selected Custom or Roll for inversion.
2. **Measure.** The decoded scan supplies the film base and measured area for inversion. A custom sample or matched roll value can replace the detected base.
3. **Density above base.** Per channel, density is the negative log of the signal relative to the film base. This removes the orange mask and cancels any linear gain shared by the signal and the base in that channel.
4. **Gray curves.** Per frame, red and blue map onto green density with a one-bend curve through the base, so neutrals stay neutral at every density. On some films neutral shadows would still come out cyan or blue. In the last two rounds of fitting, the red curve can step down and the blue up by at most 0.04 density. Both still rise from zero at the base.
5. **Crosstalk.** A fixed correction on the red–green and blue–green density differences. Neutrals pass unchanged. It was fitted to frames from 27 cameras and to frames of a color chart.
6. **Toe.** A small toe shared by all channels, expanded near the base.
7. **Back to linear.** Exposure anchor and film gamma turn density into scene-linear RGB. A color frame then sets its own black point: half of its darkest light is subtracted from every channel, since film base is black only for a frame with deep shadows. The exposure and color sliders follow as per-channel gains in stops.
8. **Saturation.** Linear, around Rec.2020 luminance, 0.97 by default.
9. **Geometry.** Straightening and cropping precede inversion. Mirroring and quarter turns follow it. Straightening uses cubic interpolation over a 4 × 4 neighborhood to retain fine detail. Measurement uses the straightened scan so the selected areas match the preview.
10. **DNG output.** A 16-bit linear DNG holds the positive pixels, profiles, previews and conversion settings.

For color, steps 3 through 7 give the linear value `L_c` of channel `c`. The signal `T_c` is measured relative to the film base `T_base,c`. The inverse gray curves map the three densities `D` to equivalent densities `E`, with green unchanged. The crosstalk correction gives `E′` before the toe.

```math
\begin{aligned}
D_c &= -\log_{10}\left(\max\left(T_c / T_{\mathrm{base},c},10^{-6}\right)\right) \\
E'_c &= \operatorname{crosstalk}(E)_c \\
L_c &= \frac{f_k\left(10^{\,(\operatorname{toe}(E'_c)-A)/\gamma}\right)}{1-k}\,2^{\,o_c} \\
f_k(l) &= \begin{cases} l-k & l \ge 2k \\ l^2/(4k) & l < 2k \end{cases}
\end{aligned}
```

Here `A` is the exposure anchor, `k` the black point, `γ = 0.7` the film gamma and `o_c` the slider offset in stops.

### Black and white

Silver blocks every color about equally, so a black and white negative needs no gray curves, crosstalk or saturation. Density above base still comes per channel, which takes out the base's tint, fog and the scan's white balance. The three densities then become one, each weighted by the light it gets through the base, since a brighter channel is less noisy:

```math
E = \sum_c w_c D_c, \qquad w_c = \frac{T_{\mathrm{base},c}}{\sum_k T_{\mathrm{base},k}}
```

Toe and γ are the same as for color, and the exposure anchor is measured the same way, so Exposure behaves the same. No black point is subtracted: black stays at the film base. The positive is that one value in all three channels of linear Rec.2020, and only Exposure acts on the pixels.

### Automatic measurement

| Value | How it's measured | Override |
| --- | --- | --- |
| Film type | Measured on cells of 4 by 4 analysis pixels in the measured area, as density above base, so white balance can't sway it. Black and white when 90% of cells lie within 0.02 density of the frame's own gray curve, and red density rises with green at a slope within 0.05 of 1. Color film fails the first wherever the scene has color, and the second even on a gray scene, because its dye layers rise at different rates. A frame spanning too little density to tell is color, the conversion that loses nothing. Detection sets the type when a frame is first measured; measuring again for a new area, base or angle keeps it | Color or B&W |
| Film base | [Automatic detection](conversion-method.md#automatic-base-detection) looks for an even patch of clear film along an edge or between pictures. It accounts for grain and light through sprocket holes. If there is no reliable patch, the app warns that no clear film was found and keeps an estimate until the user picks a sample or matches the roll | Custom, or shared across a roll |
| Measured area | The centered 85% of each side, leaving out the film holder: cells far denser than film (green density above 1.2) connected to the scan's edge, plus a small margin for the holder's soft edge. Dense cells that reach the middle of the scan are picture, and nothing is left out on that frame, so a custom area is the fix when dense picture joins the holder. This only affects measuring, not how the holder renders | Size from 50 to 100%, or drawn by hand. A drawn area includes the holder. Clipped pixels are excluded in both modes |
| Gray curves | Fitted to the frame's own near-neutral pixels, with no reference. The band narrows from ±0.15 to ±0.04 density, bins count equally, and the fit is pulled lightly toward an average across cameras | None; there are no RGB or CMY controls |
| Exposure anchor | Half the sum of the 99th percentile and the scene mean, plus a fixed offset. For color this uses equivalent green density after crosstalk. The mean excludes bare film | The Exposure slider |
| Black point | Color only. Half the light of the frame's darkest picture: the 0.5th percentile of corrected green density in the measured area, bare film left out. Light under the darkest picture rolls off toward black instead of clipping, so Blacks can still lift it | None |

Measurement runs on the scan downsampled by 4. Pixels of light through holes and gaps are left out.

### What lives where

Exposure and color balance go into the pixels. Tone shaping goes into the profile curve, so it stays adjustable in a raw editor and never costs stored data.

A settings file records the conversion model version. When the model changes, Reversal keeps the user's choices and measures the frame again. “Develop settings come from an older version of Reversal. Check your adjustments.” appears with the preview once per frame per roll visit. For settings from a newer model, the message says “newer”. It fades, and editing any setting clears it immediately. Once the edit is saved, the reminder stays cleared until the model changes again. Saving a DNG with unmodified older settings includes the reminder in Details.

Copying adjustments can change Develop without reading the scan. When that changes adjustments on a frame measured with another model, the settings file records the model used for Develop separately. Opening or saving the frame still measures it again, without repeating the reminder. A file with choices alone, as when copying to a frame that was never opened, also needs measurement and has no warning.

When saved settings contain invalid data, the frame opens with defaults and a warning that stays until dismissed or replaced. Before changing the file, Reversal saves a separate copy of the original bytes. If that backup fails, the original stays in place. Autosave, Copy and film base matching follow the same rule.

When the settings file cannot be accessed, the frame stays closed. Details shows the cause and Retry opens the frame again. Export reports a failure for that frame. A missing settings file is normal for an untouched scan.

## Controls and workflow

The screen separates what can break a conversion from what develops it: frames on the left, the image in the middle, and on the right the histogram, then Setup, then development controls. In a wide window, frame tools and Save sit in a top bar, which names the open frame; the name opens and closes the frames list, and the folder's name heads the list. There's no status bar, so the image keeps the full height and portrait layouts keep the bottom edge free. Save progress fills the Save button. It reads Stop 3/12 while frames are queued, Finishing… once all remaining frames are in progress and Stopping… as soon as the user chooses Stop. For a single DNG it reads **Saving…**. Only Stop is actionable. A screen reader announces progress as Saving 3 of 12. Everything that floats over the image shares one look. An open tool's bar, for Crop, Show areas or drawing a film base or measured area, sits at the top center and never covers the image: the image eases smaller into the room below it, the bar then fades in, and on Cancel or Done the bar fades out before the image eases back. Messages sit at the foot of the image, one at a time, and pass over it without resizing it. Measuring… appears after 200 ms and ends when the measurement finishes or is canceled. A message fades in. When another follows while it shows, the words change at once and the box takes their height, then eases to their width. Growing, it uncovers the words through a soft right edge that clears as it arrives, so they never rewrap. Message text wraps beside up to two action buttons. A message fades after three and a half seconds, longer for longer words up to eight. Successful save confirmations follow the same timing on every device, even when they include a button. A message that needs reading, such as a problem, stays until the next message or another frame opens. A click or tap anywhere on a message but its buttons and Details dismisses it; a double-click selects a word instead, and keyboards and screen readers get a Dismiss button. Bars and messages are see-through: they dim the image under them by about a quarter, without blur, and their text carries a shadow so it reads on bright pictures. While editing a rectangle, the image leaves room for its handles. When there is more to read, the message ends with a period and an underlined Details link. The link can wrap to its own line, flush with the message text. It expands or collapses the additional text in place and keeps the message visible. Escape closes a tool first, and only then a message. Actions use labeled buttons with room for a tap. The frames list shows the open frame's place in the roll, or how many are selected, and the version at its foot opens About. A folder opens on its first frame, because an empty image area only asks for a tap that's always the same. Where the frames list takes the tools' place under the image, a tap on a frame shows it and the list stays, for looking through a roll; a tap on the frame that's shown goes on to its tools. The button that opens another folder shows a folder with a magnifying glass, for where scans are found and opened. A strip of film was tried for the frames list's button and dropped: at the size of an icon it couldn't be told. Profile comes first in Tone: it changes the picture most, and the sliders refine it. Each clipping number has an arrow toward the end of the histogram it counts, left for shadows and right for highlights, so the numbers read where their names don't fit. The page keeps its own text sizes and doesn't follow the system's text size setting: the panels are laid out for those sizes, as in other imaging tools. Controls are plain sliders from −100 to +100, with 0 as the automatic result and a value you can type. Clicking or tapping a slider's label edits its value. Each slider shows its editable value above the right end of the track. In the side panel the label shares that line and the track spans the panel's width for precision. Straighten has an icon to the left and takes the rest of the row in Crop, its track level with the buttons beside it. Double-clicking a slider resets it. The page keeps its size: a pinch or a double tap doesn't zoom it, in a browser, the Mac app or the iOS app, because a zoomed page hides its own controls. The image alone zooms, within the room between the panels, which stay over it: see Zoom. Up and down arrows move between frames, except while editing a rectangle, and ⌘S or Ctrl+S saves. The look is neutral gray in the system font, with one blue for checkboxes, focus and Save. Icons share one drawing: a 1.25 px rounded stroke on a 16 px grid. Motion is brief and only shows what changed. A panel that changes height slides there, and the image resizes with it. Where the tools and the frames list share a panel under the image, on a phone and in portrait, that panel is as tall as what it shows, up to a limit: a short roll, or a black and white frame with no color tools, leaves the room to the image. A row that comes or goes, such as Center size when the measured area is drawn by hand, eases open or shut; switching panels changes what they show at once, and only the edge moves. The frames column slides in from the left and out again. The floating histogram opens by growing from its corner in one motion that uncovers a part at a time: the histogram, then the clipping numbers, then the range warning when there is one. It folds the same way back, and its icon fades in once the box has folded. When the clipping numbers or the range warning come and go as a slider moves, the box grows before their words fade in, and their words fade out before it shrinks. Bars, messages, dialogs and the floating histogram fade in, and bars, messages and the histogram fade out as they step aside. With reduced motion set on the system, everything changes at once.

If the folder cannot be read, the image area shows “Could not list files” with **Retry**. Only a confirmed access denial adds “Permission denied”. A successful read with no scans keeps the empty folder message. If a later refresh fails, the same warning and **Retry** appear in Frames. The Frames icon turns amber so the problem is visible with the panel closed. An inaccessible scan does not block other readable scans, and its name is reserved to prevent output collisions. The last list, selection and open image stay in place. Retry reads the folder again without repeating a save or copy. The first read also asks whether a save or a match is under way, and no frame opens until both are known.

Undo sits after the filename in the top bar, with a divider between navigation and editing. Below 600 px the Frames button shows just its icon to keep Undo and Save in reach. A shorter Save label leaves room on narrow phones.

Undo (⌘Z or Ctrl+Z) works on the open frame. A slider drag is one edit. An open crop, film base or measured area draft cancels first. Undo restores the previous settings and measurements together, and autosave writes them in order before a frame change or export. It leaves existing DNGs alone. The page keeps up to 50 edits per frame for the 64 most recently opened frames. Reopening a frame whose settings changed elsewhere starts a fresh history. Closing the page clears history. Copy to selected, Match film base and resetting a roll have no Undo.

When messages overlap, a save or matching result, Copy failure or Retry remains available after the newer message closes. Successful retries clear their own errors, including those hidden by another message. Opening a frame clears the previous frame’s open, preview and settings errors.

If settings fail to save, the frame stays open with its edits. The message shows a short reason when known and keeps the original diagnostic in Details. Retry saves the latest edits and, if a frame switch was blocked, opens the requested frame on success. Dismissing the message cancels that switch. A later successful autosave clears the error without changing frames. Save keeps the frames selected when it was pressed, even if the user opens another frame while settings are being written.

Both apps save settings before switching rolls. The Mac app also saves before quitting. After two seconds, “Wait until saving finishes?” offers Wait, Leave without saving and Cancel. Wait continues the same save and asks again after ten seconds if it is still pending. If the save finishes while the question is open, the dialog closes. Success continues the switch. Failure shows “Could not save settings” with Retry, Leave without saving and Cancel. Retry starts a new attempt. Cancel keeps the roll open even if the write later succeeds. Leaving does not undo a write already in progress. When quitting on Mac, the destructive choice reads Quit without saving.

On a touch screen, including a laptop's, every control answers to at least 44 px, the size fingers need, and rows are 44 px apart. Sliders get a larger thumb, and two taps in one place reset a slider, as a double click does with a mouse. Typed values are the size of their labels. An iPhone's number pads have no minus key, so there the values that can be negative open the full keyboard. A swipe up or down that starts on a slider's thumb doesn't move it. With a mouse, the layout keeps its 24 px density: at 44 px, the Develop panel would scroll on a 900 px high screen. Both densities are one layout with two sets of sizes. A frame's row in the list is 40 px with a mouse, taller than the layout's other rows, and 44 px on a touch screen like them, so its picture is large enough to tell frames apart.

On a touch screen, where the panel is under the image, on a phone and in portrait, the panel has a handle: three dots over the middle of its top edge, where the panels keep nothing, so it takes no room of its own. Room is scarcest there, and the image is what it's for. A drag sets the panel's height, from two rows up to all it has to show while the image's area keeps 160 px, and the height stays for whatever the panel shows next. The panel's edge follows the finger: below its least height the panel rides down under the page's foot with all it shows and, let go there, slides away; from away it comes up under the finger the same way. The bars at the panel's top, Setup and Develop over the tools and the folder and selection bars over the frames list, stay there while what's under them scrolls. A drag that starts on one moves the whole panel, as the handle does, while a drag on the tools scrolls only the tools, and a tap on a bar's button is still the button's. The dots alone were a small target for moving the panel, and a heading that scrolled away took the panel's name and its Reset with it. A tap puts the panel away, or brings it back at the height it has by itself. Away, the handle stays at the foot of the image in a box like the others that float there, with an arrow up, since dots in a floating box read as a menu, and messages keep above it. A strip across the panel's width was tried first and took too much of a phone's height. In portrait on a tablet the two headings' row runs across both columns of tools as one strip, with the dots in its middle. The handle steps aside while a tool draws on the image, to leave room for the bottom handle of a rectangle. The frame's name, and on a phone a tool in the bar, bring back a panel that's away. Beside the image only the frames column folds, from its button in the bar: a wide screen has the room. With a mouse there's no handle.

The layout follows the window, and in each one the frames list and the tools take turns rather than both crowding the image:

- **Wide landscape:** the three columns above. The frames column hides from the open frame's name, giving the image its width, and stays as it was left. The side panel scrolls as one under the histogram, which stays in place behind a seam.
- **From 600 px wide** the Crop button opens a drawer below the top bar. It moves the image down so the handles stay in reach. The Crop icon and its three choices come first, then Rotate and Mirror, then the Straighten icon and slider. Dividers separate the groups.
- **Portrait from 600 px wide:** the image takes the full width, and under it the tools sit in two columns, or the frames list in their place. Turning the device to portrait with a frame open shows the tools; turning back brings the frames column back as it was.
- **A phone held upright:** the image, then one panel, chosen from a bar at the bottom: Crop, Setup, Tone or Color, each an icon over its name. Setup is a wrench, Tone a disc half dark and half lit, for contrast and brightness, and Color a thermometer. A black and white frame has no Color, so Tone takes its place. Crop has two rows. The Crop icon and choices fill the first. Rotate and Mirror, a divider, and the Straighten icon and slider fill the second. The Frames icon opens the list in the panel's place. A panel takes only the height it needs, up to about four rows, and scrolls past that, so the image keeps most of the screen and barely changes size between panels.
- **Histogram, in portrait and on a phone:** it floats over the image's top right corner and shows the clipping numbers only when something clips. Tapping it folds it to an icon, which brings it back and turns amber while the DNG can't store every pixel. It steps aside while a tool works on the image. Where it's too narrow for the names, the clipping numbers show alone, under the ends of the histogram they count.

### Writing

UI text uses simple, declarative language, explains briefly, and uses established UI terms where they exist. A message says what happened and what to do. One term means one thing everywhere: a frame is one file in the list, and a scan is its whole image. Custom means set by the user, measure covers everything Reversal reads from a scan, and film terms the audience knows stay, such as film base and clear film. Clipped describes the preview. Beyond DNG range means the DNG cannot store those values. Messages over the image and warnings in a panel generally omit the final period. The Develop version reminder, dialogs and tooltips keep full punctuation.

### Setup

Setup decides how the scan is read. When Detect finds no clear film, a warning icon appears beside Film base. Opening the frame or returning to Detect shows “No film base detected. Using estimated values” over the image. The warning waits for a save result, a pending decision or the Develop version reminder to clear. It belongs to the current frame. The warning has no timer. Dismissing it leaves the icon in place, and tapping the icon shows the message again. The warning steps aside while drawing a custom sample. Cancel restores the icon, and a confirmed sample or a base from the roll clears the warning.

Returning to Detect shows “Film base detected” only when a sample was found. Changing the film type confirms the result after processing. Choosing a custom film base or measured area, or returning to Center, needs no confirmation message. If a changed sample is waiting for Done or Cancel, saving that frame prompts for a decision. Closing the editor clears the prompt.

| Control | Choices |
| --- | --- |
| Negative | Color or B&W, the film type the frame converts as. Choosing the type it doesn't read as marks Negative with a dot, and choosing the detected one again goes back to detecting; the tooltip says which. B&W leaves only Tone under Develop |
| Film base | Detect reads this frame. Custom samples clear film by hand. Roll appears only on matched frames and remains available after choosing Detect or Custom. Match film base… shares one across frames, each at its own shutter time, ISO and aperture, because a camera on automatic exposure changes them from frame to frame. When no selected frame shows clear film, the thinnest film across them sets the base, since across a roll some frame likely holds film near it. Then no frame is flagged as differing from the roll, because each frame's own base is only a guess |
| Measured | Center (size 50–100%, default 85%, without the holder), or Custom to drag over the picture by hand, which is the fix when the holder is misjudged. Sets where color and exposure are measured, never the crop |
| Show areas | Shows the film base, measured area and crop as dashed outlines on the entire scan. The crop and measured area alternate dashes so both show when they coincide. A dot in each area's color follows its name in the message. With Center, the detected holder is hatched in red and named in the message too, as auto-ignored in measurement. A custom area leaves nothing out, so neither the hatching nor the name shows. When the scan shows no clear film, the film base is only a guess with no area worth showing, so it's neither drawn nor named. Nor is a base taken from the roll, whose value didn't come from where this frame's was found |

Each group shows one choice: the one in use, or Custom while its drag tool is open. The Center size slider hides with a custom area. While Center size changes, the entire scan shows with the area it would measure drawn dashed, with no bar, since the slider being moved says what it is; in Show areas the area follows in place. Nothing is measured meanwhile: colors are measured on letting go of the slider, or after a short pause for arrow keys and typed values, as with Straighten, and then the picture comes back. A reset by double click measures at once. A film base drawn along a narrow film edge may be a line: it gets a width of 0.5% of the view, and only a drag that short both ways counts as a click and draws nothing. A measured area that thin either way is a slip and draws nothing, since colors can't be measured on a line. A dot in the frame list marks a chosen film type, or a custom film base or measured area.

The dots after a label show only once its choice departs from what's detected: Negative after choosing the type the scan doesn't read as, Film base for a custom or roll base, Measured for a custom area or Center size, and the Crop icon in the drawer or phone panel for any crop. A screen reader reads the dot as changed. Each takes its area's color: orange for the film base, light blue for the measured area, purple for the crop, and light gray for the film type, which draws no area. Red, yellow and green are kept for status, so the holder, which the analysis leaves out, is the only area in red.

### Development

| Control | Range | Where it acts |
| --- | --- | --- |
| Exposure | ±3 stops | Pixels |
| Contrast | ×/÷ 2.6 curve slope at the ends | Profile curve |
| Highlights, Shadows | ±100 | Profile curve |
| Whites | −100 rolls off the whole stored range, +100 clips sooner | Profile curve |
| Blacks | −100 crushes the black point, +100 lifts it, except at the very bottom of the stored range, where the curve has to start at 0 | Profile curve |
| Profile | Neutral, Flat, Hard | Which profile the file opens with |
| Temperature | Red and blue in opposite directions, ±0.6 EV. Color film only, like Tint and Saturation | Pixels |
| Tint | Green against red and blue | Pixels |
| Saturation | −100 is black and white | Pixels |
| Rotate 90°, Mirror | Quarter turns, left-right flip; both act on the image as shown | Pixels |
| Before Develop | Press and hold the image to see the positive with the current Setup, the Neutral profile and all Develop sliders at zero. Crop, Straighten, rotation, mirroring and zoom stay in place. Releasing returns to the edited picture. A drag or a second finger cancels the hold, and open tools keep their gestures. The histogram stays on the edited picture | Nothing |
| Original negative | Shows the scan itself in place of its positive, turned and cropped the same way. Over the picture it's a look to compare with, so it shows only while the button or N is held; from the keyboard, where a button can't be held, the button keeps it until the frame changes. With Show areas or a film base or measured area tool open, it's what the areas are judged on, so there a click or N turns it on to stay, and the choice comes back with the next of those tools on any frame. The scan's automatically detected film type and film base set the mask color and brightness. Changes to Setup and Develop leave this view unchanged. Clear film shows light gray for black and white and a typical mask orange for color film. The histogram stays the picture's. A click, or N, lets go of one the keyboard kept. The button stays in the top bar in every layout, after the Crop button where it appears | Nothing |
| Straighten | ±10°. A new angle closes Show areas and any open drag tool, but not the crop frame. Film base and colors are measured again on letting go of the slider, or after a short pause for arrow keys and typed values, never while it's held. Saving or changing frame waits for that measurement. The picture turns under custom areas. A narrow film base sample can miss clear film, so changing the angle with a custom film base gives a fading reminder with Show areas. On a phone it goes on to Setup, where the areas are adjusted. Automatic settings and a custom measured area alone need no confirmation | Pixels and measuring |
| Crop | Entire scan, Measured area, or Custom. Sets what the DNG keeps, never the colors | Pixels |

Reset, in the Develop header, returns the tone and color controls to 0 and the profile to Neutral. It leaves geometry, crop and Setup alone. On a black and white frame it leaves the hidden color controls too, so they're back as they were if the frame turns to color.

### Editing rectangles

Custom opens the same editor for crop, film base and measured area. It shows the entire scan, outlines the draft in its own color and dims the outside. Lifting a finger leaves the rectangle in place so the user can see and refine what was under it. A new film base or measured area changes the conversion only after confirmation, as one undoable edit. Save uses the confirmed settings if the starting rectangle is untouched. Once the user adjusts a sample, saving that frame requires Done or Cancel first.

For Film base and Measured, Custom opens on the current custom rectangle if there is one. Otherwise Measured starts at the chosen Center size and Film base starts on the clear film detected in this scan, even when the roll supplies the color. If the scan has no detected patch, draw one to enable Done. Accepting the starting rectangle makes it a custom sample. Cancel keeps the previous setting.

Custom crop opens on the last custom crop if there is one, otherwise on the crop in use, which starts as the entire scan. Choosing Entire scan or Measured area keeps the custom crop with the frame's settings, so Custom brings it back. The remembered rectangle stays out of the DNG and doesn't count as an edit.

| Action | Result |
| --- | --- |
| Drag a corner or edge | Resizes the frame. Shift on a corner keeps its shape. The frame stops at the scan and at a minimum size |
| Drag inside | Moves the frame. A frame filling the scan can't move, so this draws a new one |
| Drag outside | Draws a new frame |
| Arrows | Move the frame, or the focused edge or corner, by one screen pixel. Shift moves by 10. Tab reaches the edges and corners |
| Done or Enter | Applies the frame |
| Cancel or Escape | Discards the draft and keeps the previous setting |
| Entire scan or Measured area | Closes the frame and uses that choice |
| Changing frame, opening another area tool, or Match film base | Applies an open crop and discards an unconfirmed sample |
| Saving with an open crop | Applies the crop first |

Rotate and Mirror keep the rectangle in place on the scan. Straighten keeps a crop open and closes sampling tools. The markers sit outside the selected pixels. On narrow film edges the handle targets move outward so opposite edges stay independently adjustable. On touch screens, dragging between the corner and middle marks moves a thin strip. The image keeps extra room for the handles while editing a sample, even with the panel pulled up.

### Zoom

Checking a roll means seeing whether each scan is sharp and reads correctly, which a fitted image can't show. The image fits the room between the panels and zooms from there up to twice the scan's own pixels. A pinch, or Control and the wheel, zooms around where it points. A double click or double tap goes to 100%, one scan pixel to one screen pixel, around that point, and again goes back to the fit, eased. Where 100% is within 15% of the fit, it goes to twice that instead, so it always shows a change. Zoomed in, two fingers on a touch screen or trackpad move the image, and so does a drag with Space held while the pointer is over the image. One finger on a touch screen moves it too, as it does in every picture viewer, and a finger left down after a pinch goes on moving it, unless a tool that draws is open: then the finger belongs to the tool, so a film base, a measured area or a crop can be drawn while zoomed in, and two fingers move the image. A plain drag with a mouse never moves the image. Two fingers landing restore the draft as it was before the drag, and a tool starts nothing with a second finger. The image never leaves room beside it that it could fill, and the bars and messages stay over it.

| What happens | What the zoom does |
| --- | --- |
| Another frame opens, or a tool closes, and the image keeps its size | Stays, place included, so a roll can be checked at one spot |
| The image changes size, as between a crop and the entire scan, or after a quarter turn | Back to the fit |
| A tool opens from the picture, or Center size changes | Back to the fit, since both work on the entire scan. From one tool to another it stays |

Zooming is only a way of looking. It changes no setting, so nothing is measured again or saved for it, and the histogram stays that of the whole picture.

The preview has a quarter of the scan's pixels each way: all that a fitted image shows, and quick enough to follow a slider. Rendering the full scan for every slider step would cost that speed, so the preview stays what sliders, tools and the histogram work on. Once the image is zoomed in and shown larger than the preview's own pixels, the part in view is rendered from the full scan and laid over the preview, with a margin of 15% around it so a short move needs no new one, at the screen's resolution or the scan's, whichever is less, up to 3200 pixels on its long side. It's asked for 0.2 s after the view and the settings come to rest, so neither a pinch nor a slider waits for it: while either moves, the enlarged preview shows, and the sharp part follows. The original negative gets the same, and the last sharp part of each is kept, so holding the negative to compare stays sharp. The part is framed by the preview's pixels, so it lies over the preview exactly.

The engine keeps the full scan of the frame on screen for this, in 16 bits a channel, which holds what a sensor records in half the memory: 144 MB for 24 megapixels. A frame keeps it from being opened, so its first zoom is sharp at once; a frame that was kept ready to show decodes it again when first zoomed, and so does a scan over about 26 megapixels on iOS, where memory is tight. Only one frame's is kept, and it's let go when another frame opens, when a save or a roll's film base starts, since those decode scans of their own, and when the system is short of memory, after which none is decoded for 30 s.

If the standard preview fails, the last usable image of this frame stays on screen. “Could not update preview” stays with **Details** and **Retry**. Retry uses the latest edits. A successful update or opening another frame clears the error. Only a confirmed allocation failure adds “Out of memory”.

If full-resolution detail fails, the standard preview stays visible without a message. The page asks for the part still in view when the engine's memory pause ends. For other transient failures it tries once more after a second. Panning or zooming can request detail again.

### Profiles

| Profile | Rendering |
| --- | --- |
| Reversal Neutral | The standard S-curve, with a short roll-off above frame white |
| Reversal Flat | Low contrast, with the whole stored range rolled off below white |
| Reversal Hard | More contrast, plus 1.15 saturation in a look table. It was called Vivid, and settings that say so still open |

All three share the tone sliders. The DNG carries all three. A black and white frame gets Reversal B&W Neutral, Flat and Hard instead: the same curves, with a look table holding saturation at 0. White balance or saturation moves in an editor then can't tint the picture, and toning applied after the profile, such as color grading, still works.

### Feedback

The preview uses a quarter-size scan and the chosen profile's curve in ProPhoto, approximating how a raw editor opens the file. The histogram shows display clipping. Its tooltips describe only the preview because the DNG measurement may cover a smaller area. At 0.05% or more, a separate warning shows the percentage of pixels with at least one channel at or above the DNG limit. It counts all pixels in the crop, or the measured area if there is no crop. The tooltip suggests lowering Exposure to preserve highlights. In the side panel it fades in over the top of the histogram, across its width, so the panel doesn't move under a slider being dragged; where the histogram floats, it sits under the clipping numbers. Values clipped only in the preview are recoverable. Values beyond DNG range are lost.

### Frames and saving

- **Settings:** each frame remembers its settings from the first change.
- **Pictures:** each frame in the list has a small picture beside its name. A frame that has been open since the app started shows its positive as its settings stand, a saved frame shows its DNG's picture, and any other the preview its camera stored in the scan, which shows the negative. No scan is decoded for it: the list of a roll asks for every frame, and a decode takes seconds. So a frame whose settings changed while it wasn't open, or that was edited before the app last started and not saved, shows its DNG's picture or the camera's until it's opened. Only the frames in or near what the list shows are asked for, one at a time and after the open frame's image, so the open frame's own work isn't held up, and a row scrolled past before its turn isn't asked for. A scan that stores no preview has an empty place until it's opened.
- **State:** the list shows `saved` or `edited` under the name. A frame counts as edited when its settings or film type differ from its DNG's, or from the automatic ones if it has no DNG, so going back clears the label.
- **Saving:** select frames to save them together in the background, each with its own settings. Untouched frames get the automatic conversion, and Stop lets the frames in progress finish and starts no more. A save that's cut short, because the app was closed or the device needed a rest, leaves its unsaved frames listed in the folder. Immediately after an interruption and on reopening the roll, the message shows how many frames remain, such as “7 frames left to save”. Only Cancel and Resume appear as actions on this offer, even when some DNGs have already been saved. Resume saves those frames still waiting. Cancel discards the remaining list and keeps all saved DNGs. Tapping the message or choosing Dismiss hides it until the roll reopens. Changing frames leaves the offer in place. A message that needs reading can interrupt it, and the offer returns when that message is dismissed. Starting another save replaces the list. Choosing Stop clears the queue without offering to resume. The result shows how many DNGs were saved out of the total. The result names the DNG by its path from the open folder, such as `positives/<name>-positive.dng`: the folder is named on screen, and its full path is long and says nothing inside an app's own storage.
- **Copying adjustments:** Copy to selected, in the Develop heading, replaces profile, tone and color on the selected frames. A black and white source copies profile and tone and leaves each destination's color adjustments alone. Every frame keeps its Setup, crop, straightening, mirror and rotation. The confirmation names the settings and counts the destination frames, excluding the open frame. It says “This can't be undone” and offers Cancel and Copy. Changing the selection, open frame or film type closes the question. Copy uses the values shown when confirmed. Undo still acts on the open frame. Success and Reset confirmations fade. A copy failure stays on screen and names the frame when known. Details gives the cause and how many frames were updated when known. Copy runs without decoding scans. A frame that was never opened is measured when next opened or saved. Copy is unavailable during another copy, a save or film base matching.
- **Roll:** The selection in Frames defines which frames receive the match. An empty selection means the whole roll. Match film base… measures at least two frames without changing them. The review checkboxes choose only the reference readings. Detected and custom samples start checked. If all readings are estimates, all start checked. At least one reference is required. The match uses the median of the checked readings. If any channel differs by more than 6% after exposure compensation, the largest signed difference appears beside the reading. Tap it for an explanation. When only estimates are checked, the action says Apply estimate and differences stay hidden.
- **Applying a match:** Every target frame switches to Roll, including frames with custom samples. The frame keeps its local sample for Custom and for future matches, so a previous match never contributes to a new one. Gray curves stay per frame. A roll has one match. Before replacing it, review says how many frames outside the selection will return to their own readings. Reset beside Show areas asks for confirmation and removes the match across the entire open roll regardless of selection. Frames using Roll return to their own custom or detected base. Local choices made since matching stay in effect. The reminder to check a custom film base after straightening appears only while Custom is in use. Under Roll the matched value stays the same, and Reset does not mention an earlier straightening. Inactive choices stay out of the DNG and do not count as edits. Both operations can be stopped while frames are prepared, including on the last one. Writing starts only after every affected frame is ready, so when settings can't be accessed or changed meanwhile, no frame changes and Details names the frame. If a write then fails, the frames already written get their settings back, and Details counts any that couldn't. That includes a frame outside the selection whose settings cannot be accessed, because it might be matched too. The dialog stays open and settings stay locked until the outcome is known, also after a lost connection or a reloaded page. The open frame then shows the settings on disk. If a request gets lost or Reversal restarts meanwhile, a message says that the outcome could not be confirmed. Matching is opt-in because a shared base can add a color cast on some rolls.

### Opening a roll that needs an update

The first folder listing reports the next decision needed before opening a frame, editing or resuming a save. The shared page presents it in the apps and the local web UI. After a successful change the page asks for a fresh listing. This lets several updates run in order and lets the roll itself say which ones remain if the app closes. Once the editor opens, refreshing the frame list cannot start an update. This keeps edits available even if a scan moves or another page lists the folder during a write.

Each match saves its target frames, checked references, sampling areas, straightening angles and the RGB applied to each frame in `positives/roll.reversal.json` beside the frame settings. For imported rolls those files stay inside the app. A separate version tracks whether the film base measurements are still usable. A change to gray curves alone does not require another match. When opening a roll, Reversal checks the matched values in the remaining frame settings against the record. Removing a scan, even a reference, leaves those values valid. Replacing them in an older app can make them incompatible.

When a frame still has a match and the record is missing, incomplete or incompatible, **Update film base match?** offers these choices.

- **Measure Again** reads only the frames that still have a match. If an older record has the same targets and usable settings, Reversal reuses its exact references and areas. Otherwise it asks the user to review references with the usual defaults. Older rolls never recorded which frames were checked. Canceling review or stopping measurement goes back to the question.
- **Reset** restores local film bases and removes the roll record without decoding the scans. Each frame is measured when next opened or exported, so a damaged scan cannot prevent access to the others. With only one matched frame left, Reset and Cancel are the only choices.
- **Cancel** returns to the roll library or folder picker without writing settings. In the single-folder browser UI, **Open Roll** returns to the question.

Both changes keep Crop, Develop and any later choice of Detect or Custom. They cannot be undone. Existing DNGs stay as saved. An error leaves the question available for retry.

If a frame’s settings are inaccessible when opening the roll, the update skips that frame. It stays closed while the other frames open. If access returns, Retry checks the recovered match. A stale match requires reopening the roll before using that frame. Ordinary matching and Reset in the editor still require access to all frame settings.

### CLI

`reversal convert` exposes the same adjustments as flags and takes `--roll` for several inputs, leaving out frames with no clear film unless none has any. Without `--roll`, a frame that shows no clear film converts with a guessed film base and a warning that says so, as Setup does in the page. A file that can't be read, or whose DNG can't be written, is reported and the others still convert; the run then ends with an error that names the files that failed, and under `--roll` such a file gets no say in the roll's film base. What can be told before any work stops the run at once: an output folder that isn't there, or an output that would replace a source file or a file Reversal didn't write. `reversal ui` opens the web UI on a folder. The README lists every flag.

## Architecture

One engine library, `reversal-core`, holds all conversion logic. Every surface is a thin adapter over it, so a conversion comes out the same from any of them.

```mermaid
flowchart TD
    cli["Command line: reversal convert"] --> core
    web["Web UI: reversal ui"] --> core
    mac["Mac app: a window around the web UI"] --> web
    ios["iOS app: the same page, with the engine linked in"] --> core
    core["reversal-core: decode, invert, write DNGs"]
```

### Components

| Part | Responsibility |
| --- | --- |
| `crates/reversal-core` | Decode, invert, render previews, write DNGs; no UI, servers or host SDKs |
| `crates/reversal-cli` | The `reversal` binary: `convert`, plus the `ui` server, batches and per-frame settings |
| `crates/reversal-cli/ui` | The web page, embedded in the binary |
| `packaging/macos` | The Swift window, icon and disk image build |
| `crates/reversal-ios` | The engine as a static library with a C interface, for the iOS app |
| `packaging/ios` | The iOS app: Xcode project, Swift shell and engine build script |

### Shared page and native shells

The Mac app shows the same web page as the browser. The Swift window starts the engine, lets the user choose a folder and can reveal a file in Finder. Both the Mac app and the web UI open directly in a folder of scans, without a welcome screen.

The iOS app for iPhone and iPad shows the same page. Since iOS can't start a separate engine process, the app links the engine into its own process. The page loads from `reversal://app`. Each request becomes a direct call into the engine, with no server or listening port. The engine is private to the app and can keep working while the page is in the background.

The iOS shell handles files outside the app, shares DNGs with Photos, Files and other apps, and handles purchases through the App Store. The page asks the shell which features it supports and adapts its own controls. For example, after a save the page offers **Share…** on iOS and **Show in Finder** on the Mac. Neither shell edits the page from outside.

The engine serves licenses and copyright notices from a folder named by the shell. Each notice opens in About, since users can't browse the files inside an iOS app. About also states that Reversal collects no data and gives the address of the privacy policy.

### Launch and navigation on iOS

#### Launch and loading screens

The shell covers the time before the page is ready. The static launch screen centers the film layers of the app icon on a gray background, without the Home Screen icon's square. When the app takes over, the mark stays in place and the system spinner appears below it.

The page signals readiness when it has listed the frames. The loading screen then fades, or disappears immediately with Reduce Motion. It also clears if the start screen opens, the page fails to load or ten seconds elapse. There is no minimum display time. Returning from the background never shows the loading screen.

Since iOS doesn't supply the app with an image of its own icon, `packaging/ios/loading-icon.sh` uses Icon Composer's renderer to generate the artwork when the icon changes. It uses the default glass appearance. Dark, clear and tinted Home Screen variants and highlights that move with the device don't carry over.

#### Welcome and start screen

On first use, the start screen opens with a welcome and a single **Continue** button. It explains what Reversal does, how to prepare camera raw files with some clear film edge in view, and where to finish the positive DNGs, including in Apple Photos.

The welcome belongs to the Swift start screen because the editor page loads only after a folder opens. The app marks the welcome as seen in its settings when the user presses Continue or opens a folder. An existing roll or a remembered folder also counts. Deleting the rolls or losing the last folder doesn't bring the welcome back. The question mark button on the start screen opens it again on demand.

The start screen puts existing rolls first and marks the open one. Options to copy scans into the app follow, then the option to work on a folder in place. The screen also provides access to Reversal Pro and feedback.

#### Toolbar and display

The first toolbar button opens the start screen. It shows the film layers of the app icon because the start screen offers more than a choice of folders. The folder button at the head of the frames list also opens it. The start and share buttons sit at opposite ends of the bar as gray icon buttons. Both lead away from editing the image.

The page's background extends under the home indicator while its controls stay above it. iPhone uses portrait orientation. In landscape, a single tool panel beside the image would leave about a third of the screen for judging the conversion. iPad rotates freely.

#### Source and feedback links

Feedback at the end of the start screen identifies Reversal as open source and links to the repository. The welcome has the same information in a short line under its three points.

Only the start screen offers a link to write an App Store review. It opens the store's review page directly because the system can decline to show a rating prompt. The link is omitted from builds without an App Store ID.

### Scans and rolls on iOS

There are four ways to bring scans into Reversal.

- Open a folder in place.
- Copy files or a folder from Files, a card or a drive.
- Choose raw photos from the photo library.
- Open raw files in Reversal from another app.

The system folder picker can return a file from search or recent items. In that case the app explains what happened and asks again. The engine accepts only a folder.

The system photo picker hands over just the selected photos, so importing doesn't require access to the whole library. Reversal imports only raw photos and reports how many it skipped. A JPEG or HEIC of a negative has already lost information the conversion needs.

A roll of 36 raw files can occupy one to two gigabytes. The start screen lists each imported roll's scan count, DNG count and size, plus total storage use. Its menu offers **Share DNGs…** for all saved DNGs in that roll, Rename and Delete. Deletion requires confirmation and reminds the user to keep a copy of any DNGs they need. The original files stay where they are.

### Saving and sharing on iOS

#### Saving in the background

From iOS 26, the app requests a background task that shows progress and lets the user stop the work. On earlier versions, or if iOS declines the request, the app gets about half a minute. Saves run more slowly off screen and return to full speed in the foreground.

When time runs out or the device reaches its critical thermal state, the app pauses the save and offers to resume the remaining frames. On a memory warning it releases frames cached for display.

#### Sharing saved DNGs

The system share icon follows Save in the toolbar, where it stays visible even when the frames list covers the bottom of the screen. It opens the system share sheet directly, with Photos, Files and other apps available in one tap.

- **Toolbar.** Share the selected frames' DNGs, or the open frame's DNG if nothing is selected.
- **Save message.** Share only the DNGs written by that save. The message names the DNG without its folder. The frames stay selected after the message fades, so they can still be shared from the toolbar.
- **Roll menu.** Share every saved DNG in that roll.

#### Save to Photos

The share sheet's standard Save Image action would save only the small preview embedded in the DNG. Reversal's **Save to Photos** sends the DNG itself as a raw photo. Only one save to Photos can run at a time. While it runs, the share sheet omits that action.

The share sheet closes before the transfer finishes. A panel in the center of the window shows a spinner and the DNG's name for one file, or a progress bar, count and Stop button for several. The panel floats above the app and leaves controls outside it available.

A checkmark and **Saved to Photos** confirm success. If stopped, the panel shows a stop symbol, **Stopped** and the number saved. The panel fades after a moment with the app on screen, or on a tap. Errors appear in an alert.

### Free version and Reversal Pro

The iOS app is free to download. One App Store purchase unlocks Reversal Pro permanently, with no subscription. The name is the same on the start screen, purchase sheet and store. The command line, web UI and Mac app have no purchase restrictions.

#### Import limits

The free version includes every conversion control, full-size DNGs and saving any number of selected frames. This lets users judge the conversion on their own film before buying. They can import individual files from Files, choose raw photos or open raw files from another app. Settings stay with the imported roll inside the app.

Reversal Pro adds folder and removable media imports, working on a folder in place and rolls of more than 10 scans. Only working in place writes settings alongside the user's original scans.

The shell checks each import before it starts. A save limit would need separate checks in the page, the shell and the start screen's roll export, and the DNGs would still be accessible in Files.

- **Folders and removable media.** In the free version the folder pickers stay closed. The app can't reopen an external folder even if it was the last one used. The same import rules apply to files opened from other apps. Scans received separately from a refused import wait until the purchase sheet closes.
- **Roll size.** The shell refuses an import that would take a roll past 10 scans, even across several imports. It estimates the number of new frames by file name and size before reading the contents. The import itself compares names and contents, so a duplicate takes no extra space in the roll and a different scan with the same name becomes a new frame.
- **Photo library.** Photos go into one roll per day. The picker allows only as many selections as there are places left. When the roll is full, the app offers Reversal Pro before opening the picker.

The limit applies to imports. A folder placed manually in the app's directory through Files appears as a roll and opens in the free version regardless of size.

#### Sharing in the free version

Since the free version always saves inside the app, a successful save opens the share sheet automatically. The shell tells the page whether to share automatically and signals changes after a purchase or refund. The sheet opens only when the page is visible and no question is open. If a save reports problems, the list of problems takes its place. Sharing remains available in the toolbar.

#### Purchase sheet

A lock marks each paid feature on the start screen. Choosing one opens the purchase sheet and names the feature under the title. The start screen also has a direct link to the sheet with a description of the free version. Swift presents the sheet because these choices are available before the editor page loads.

The purchase sheet and welcome share a header. The icon and title sit over a full-size detail of a negative with the grain visible, dimmed and faded to keep the words legible. At the largest text sizes the icon gives its space to the text.

The sheet lists what Reversal Pro adds. A separate purchase panel explains the one-time payment, perpetual license and absence of a subscription. It compares the price with a roll of film and includes a short request for support from the author. These terms appear near **Buy**, where they are easier to read than in a footnote. The App Store supplies the price in the buyer's currency. **Restore Purchases** recovers an existing purchase after a new install.

#### Purchase state

The last known purchase state is cached so launch can proceed while StoreKit checks it. A refund locks the paid features again.

- A purchase awaiting approval, such as Ask to Buy, shows as pending. Approval unlocks Reversal Pro even if the app was closed when approval came through.
- Canceling a purchase shows no message.
- If the App Store can't be reached, the sheet offers to try again. If the store responds without a product for sale, the sheet says Reversal Pro is unavailable. Purchases already recorded on the device stay unlocked.

### Rules

- **Deterministic:** the same input and parameters give a bit-identical output.
- **Non-destructive:** files are written through a temporary file, sources are never replaced, and an existing file is only replaced if it is a positive Reversal wrote.
- **Local only:** the server binds to loopback and refuses other hosts, other origins, non-JSON posts and what another site loads without a preflight. The page runs under a content security policy that allows only its own files. The Mac app chooses a free port and its engine exits with the app.
- **Parallel:** pixel work and the DNG's compression use all cores. Decoding runs one frame at a time, because LibRaw isn't used in its thread-safe form.
- **Precision:** processing runs in 32-bit float and quantizes only on export.

## Tech stack

| Need | Choice | Note |
| --- | --- | --- |
| Language | Rust, stable, Cargo workspace | Memory-safe parsing of untrusted files |
| Raw decoding | LibRaw over its C API, under the CDDL 1.0 in every build | System library in development; in the Mac and iOS apps, 0.22.3 built in statically, without OpenMP, lcms or libjpeg |
| DNG writing | A dedicated LinearRaw writer, including lossless JPEG | No Adobe SDK in the product |
| JPEG previews | `jpeg-encoder` | Always without chroma subsampling |
| Embedded previews | LibRaw finds the one a camera stored, `jpeg-decoder` reads it | Decoded at a fraction of its size, in Rust with no further dependencies |
| Web server | `tiny_http` | One small dependency, no framework |
| Settings and arguments | `serde`, `serde_json`, `clap` |  |
| Web UI | Plain HTML, CSS and JS | No frontend build step |
| Mac app | Swift, Cocoa and WKWebView | arm64, macOS 13 or later, signed with Developer ID and notarized; building it needs Xcode |
| iOS app | Swift, UIKit, SwiftUI and WKWebView | iOS 17 or later, with the engine linked in as a static library and the purchase through StoreKit; building it needs Xcode |
| License | Mozilla Public License 2.0 | Open source, can be sold in app stores, and improvements to existing files stay open; the photos in the README screenshots aren't covered |
| Tests | `cargo test`, on small synthetic images | CI runs them on Linux and macOS; golden reference images aren't built yet |

## Known limits

The [Decision Log](decision-log.md#test-sets-and-reference-conversions) describes how the author curated the reference conversions. All photographic examples come from the Main set, the author's own scans with publication rights. The Online set consists of files shared with the author online. The author has no authorization to publish or redistribute those files or their conversions.

- **Film:** slide film is out of scope. Film type detection was tested on two cameras and one light source each; black and white was checked by eye, with no reference conversions. Chromogenic black and white film is untested.
- **Cameras:** the starting gray curves and the crosstalk correction were fitted to scans from 27 cameras, most with one to five frames. Other cameras that LibRaw reads should open.
- **Full strips:** the centered area doesn't suit them, so set a custom measured area and crop there.
- **Film base:** detection reports no clear film on scans with little or no visible edge, and can miss an uneven one. Set a custom film base, or match it across the roll.
- **Metadata:** of the scan's EXIF, the DNG keeps the date, exposure and focal length. The camera's and lens's names, the location and the rest aren't copied. The date is when the film was scanned, not when the picture was taken: the one date LibRaw reads from the file, so a date edited into the scan afterwards may not be it. A value no tag holds is left out, such as an ISO above 65535, and so is the date of a Canon CRW, which LibRaw reads in a way that depends on the computer's time zone. A scan made in the hour that the clocks of the computer's time zone skip when summer time starts gets a date an hour off there.
- **Mac app:** Apple Silicon only, and it can't read DNGs with lossy JPEG compression.
- **iOS app:** it can't read DNGs with lossy JPEG compression either.

[GitHub issues](https://github.com/janwiktor/reversal/issues) track which of these may change.

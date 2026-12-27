# Reversal: Product Spec

Reversal turns a camera scan of a film negative into a positive raw file that edits like a normal photo. This doc is the source of truth for what the product is and why. [Conversion Method](conversion-method.md) describes the conversion step by step, with its formulas and the evidence for each step. The [Research Notes](research-notes.md) index every test and rejected option for the conversion and file format.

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
| Metadata | Source file name and all settings in XMP | The conversion can be repeated |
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

Raising Exposure or curves in Apple Photos clips bright highlights sooner than in Camera Raw, and turns saturated colors near white to white, because Photos applies its edits through a tone curve rebuilt from three samples of the profile's. Camera raws show it too, but the headroom our curves roll off makes it start sooner. For frames with bright highlights, set exposure in Reversal, or edit in Camera Raw or Lightroom.

## Conversion science

Conversion happens in density and writes a scene-linear positive. Film records log exposure as optical density, and density is additive: the orange mask is a constant per-channel offset, so it subtracts exactly. In plain RGB the same operation is a multiplication, which is why curve-based inversion fights color balance. Black and white follows the same principle with one silver image in place of three dye layers.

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
9. **Geometry and writing.** Straighten and crop come before inversion, mirror and quarter turns after. Straightening reads each pixel with a cubic over the 4 by 4 scan pixels around it, which keeps fine detail. Measuring reads the straightened scan too, so the areas match what's shown. Then the DNG is written.

Steps 3 to 7 per channel c:

```latex
L_c = \frac{f_k(10^{\,(E'_c - A)/\gamma})}{1 - k}\, 2^{\,o_c}, \qquad f_k(l) = \begin{cases} l - k & l \ge 2k \\ l^2 / 4k & l < 2k \end{cases}, \qquad E'_c = \mathrm{toe}(\mathrm{crosstalk}(g_c(D_c))), \qquad D_c = -\log_{10}(T_c / T_{\mathrm{base},c})
```

Here T is the signal, T\_base the film base, g\_c the inverse of the frame's gray curve (identity for green), A the exposure anchor, k the black point, γ = 0.7 and o\_c the sliders in stops.

### Black and white

Silver blocks every color about equally, so a black and white negative needs no gray curves, crosstalk or saturation. Density above base still comes per channel, which takes out the base's tint, fog and the scan's white balance. The three densities then become one, each weighted by the light it gets through the base, since a brighter channel is less noisy:

```latex
E = \sum_c w_c D_c, \qquad w_c = \frac{T_{\mathrm{base},c}}{\sum_k T_{\mathrm{base},k}}
```

Toe and γ are the same as for color, and the exposure anchor is measured the same way, so Exposure behaves the same. No black point is subtracted: black stays at the film base. The positive is that one value in all three channels of linear Rec.2020, and only Exposure acts on the pixels.

### Automatic measurement

| Value | How it's measured | Override |
| --- | --- | --- |
| Film type | Measured on cells of 4 by 4 analysis pixels in the measured area, as density above base, so white balance can't sway it. Black and white when 90% of cells lie within 0.02 density of the frame's own gray curve, and red density rises with green at a slope within 0.05 of 1. Color film fails the first wherever the scene has color, and the second even on a gray scene, because its dye layers rise at different rates. A frame spanning too little density to tell is color, the conversion that loses nothing. Detection sets the type when a frame is first measured; measuring again for a new area, base or angle keeps it | Color or B&W |
| Film base | The largest even patch of the brightest film, trying the film's edges first, then a strip across the scan such as the gap between frames. Holes, markings and picture detail break a patch's evenness, and the holder is darker. Light through sprocket holes that the scan didn't clip is brighter than film and as even, but in patches too short for a film edge: when the brightest patches are that short, stand 0.1 in density clear of the rest, and have even film of the next level around them, as holes punched in clear film do, the search goes on below them. A short patch of clear film with picture around it stays the best guess. Nothing on film is thinner than its base, so a base more than 0.05 in density darker than the measured area's thinnest film, its 99th percentile of light in any channel, was misread, on an even patch of picture or on falloff at the scan's edge: it's raised to that light and counts as no clear film. A base found around holes is left alone, since the film beside them confirmed it. On grainy film, where no patch is even pixel by pixel, a patch counts as even when grain averages out over it, and must then run along a quarter of a side. On the coarsest grain, where that finds nothing either, the parts of a patch may differ by what the grain measured there explains, and a patch takes in the odd spot that still differs, but must then be more than a thin line. Saying detection failed is preferred to marking an unwanted area: when no patch looks like clear film, the app warns, keeps a best guess for the conversion, and asks for a custom film base or a roll base | Custom, or shared across a roll |
| Measured area | The centered 85% of each side, leaving out the film holder: cells far denser than film (green density above 1.2) connected to the scan's edge, plus a small margin for the holder's soft edge. Dense cells that reach the middle of the scan are picture, and nothing is left out on that frame, so a custom area is the fix when dense picture joins the holder. This only affects measuring, not how the holder renders | Size from 50 to 100%, or drawn by hand. A drawn area is measured exactly as drawn, holder included |
| Gray curves | Fitted to the frame's own near-neutral pixels, with no reference. The band narrows from ±0.15 to ±0.04 density, bins count equally, and the fit is pulled lightly toward an average across cameras | None; there are no RGB or CMY controls |
| Exposure anchor | Half the sum of the 99th percentile and the scene mean, plus a fixed offset. For color this uses equivalent green density after crosstalk. The mean excludes bare film | The Exposure slider |
| Black point | Color only. Half the light of the frame's darkest picture: the 0.5th percentile of equivalent green density in the measured area, bare film left out. Light under the darkest picture rolls off toward black instead of clipping, so Blacks can still lift it | None |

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

The Mac app shows the same web page as the browser, so there is one UI to maintain. It adds only what a page can't do: start the engine, choose a folder and show a file in Finder.

The iOS app, for iPhone and iPad, is on the App Store. It shows the same page, with the engine linked into the app, because iOS can't start another process. The page loads from the app's own scheme, `reversal://app`, and each of its requests is a call into the engine. There's no server and no port, so nothing outside the app can reach the engine, and nothing stops answering while the app is in the background. Its Swift side adds only what a page can't do there: reach files outside the app, hand DNGs to Photos, Files and other apps, and sell the full version through the App Store. The page asks its shell what it does differently, and adapts itself: where the shell hands saved DNGs to other apps, the button after a save reads Share… in place of Show in Finder. No shell changes the page from outside. About lists the license and copyright notices of what the app has built in, each opening in place, because the files inside an app can't be browsed on an iPhone or iPad. About also says that Reversal collects no data, with the address of its privacy policy, which app stores ask to find inside the app. The engine serves them from a folder the app names, so any shell that carries notices can show them the same way. Where a shell hands DNGs to other apps, a share button follows Save, for the DNGs of the selected frames or of the open one, since handing a DNG on is the step after saving it. It's in the bar because on a phone the frames list closes over anything at its foot, and it carries the system's share sign because it opens the system's share sheet directly: Photos, Files and other apps are all there, and a list of the app's own in front of it only added a tap. Photos gets each DNG as it is, as a raw photo, from the app's own Save to Photos in place of the sheet's Save Image, which would save only the small preview inside the DNG. Since the share sheet has closed by then, and a roll takes a while, a panel in the middle of the window shows the save: a spinner and the DNG's name, or for several a bar, their count and Stop. It floats over anything the app shows, and touches outside it reach the app. When the save ends it says Saved to Photos, or Stopped with how many went in, with a mark, and fades a moment after the app is on screen, or on a tap; a problem gets an alert instead. One save to Photos runs at a time, so the share sheet doesn't offer another meanwhile. Where a shell has a start screen, the way to it is the first button in the bar, always in view. It carries the app's mark, the film layers of its icon, and not the folder that heads the frames list, though both open the start screen, because the start screen has more than folders: the rolls, the ways to get scans in, the full version, and where to send feedback. That button and the share button lead away from the work on the image, so both are icons in gray buttons, one at each end of the bar. Share… in the save message covers only the DNGs that save wrote. The message names the DNG without its folder. After it fades, the frames stay selected so the toolbar can still share them. A save goes on while the app is off screen: from iOS 26 as a task the system shows with its progress, and before that for the half minute iOS allows. Off screen iOS slows the work, and it's back at full speed when the app is. When that time runs out, or the device reaches its hottest state, the save stops for now and the rest is offered again. On a memory warning the app lets go of the frames it keeps ready to show. The system's folder picker can hand over a file, from a search or its recent items: the app then says so and asks again, and the engine opens nothing that isn't a folder. Scans reach it four ways: a folder used in place, files or a folder copied in from Files or a card, raw photos chosen from the photo library, and raw files that another app opens in Reversal. From the photo library only raw photos come along, because a JPEG or HEIC of a negative has lost what the conversion measures; the app says how many stayed behind. The system's photo picker hands over what was chosen, so the app asks for no access to the library. Its start screen puts the rolls first, since after the first one they are why the app is opened, then the ways to copy scans in, then opening a folder in place. It marks the roll that's open. It lists the rolls copied into the app, each with its scans, DNGs and size, and their total: a roll of 36 raws is one to two gigabytes, and a phone fills. The menu on each roll offers Share DNGs… for all its saved DNGs, along with options to rename or delete the roll. Deleting asks first and reminds the user to keep a copy of any DNGs they need. The original files stay where they are. Before the first scans are in, the start screen opens with a welcome in its place: one screen that says what Reversal does, how to prepare scans, which is as raw files from the camera with some clear film edge in view, and that the DNGs are finished in a raw editor, Photos among them. It's one screen with one button, not pages to swipe through, because there are three things to know and the next step is the start screen under it. It shows until Continue is pressed once, and never again once the app has opened a folder or has a roll or a last folder, also after those are deleted, so nobody who has opened scans is told what the app is for. It's part of the start screen, in Swift, because the page only loads once a folder is open, and that it was read is kept with the app's settings for the same reason. A question mark button on the start screen brings it back. The start screen ends with a Feedback section, apart from the page's About with its notices: that Reversal is open source, a link to its repository for feedback, and a link that opens the App Store at writing a review. The review link opens the store's page and doesn't ask the system for its rating prompt, which the system may decline to show, so a button would sometimes do nothing. It needs the app's number in the store, and stays away in a build without one. The welcome says the same about the source and feedback in a small line under its three points, and has no review link, since nobody reading it has used the app yet. The Mac app and the web UI start in a folder of scans and have no welcome. The page runs to the screen's lower edge: what's at its foot fills the strip under the home indicator with its own background and keeps its controls above it, where a strip of the app's background was left before. From the launch until the page can be used, the app shows the film layers of its icon in the middle of the screen with the system's spinner under it. They are drawn without the icon's own square, on the screen's gray, because the square is the Home Screen's frame for an icon and on a screen of its own the layers are the mark. The launch screen, which iOS shows first and which can't move, is the same picture in the same place on the same gray, so the spinner is all that appears when the app takes over. This is the shell's to do, because it covers the time before there is a page. The page says when its frames are listed, and the screen then fades, or goes at once with reduced motion set; it also goes when the start screen comes up in its place, when the page fails to load, and after ten seconds whatever happened, so it never stays over the app. It isn't held for a time of its own: a page that's ready at once shows at once. A return from the background doesn't show it. The icon is a picture of the app's icon drawn ahead of time by Icon Composer's renderer, with the glass look of the Home Screen's default icon, because iOS gives an app no picture of its own icon. It doesn't follow the Home Screen's dark, clear or tinted icons, or its highlights that move with the device. `packaging/ios/loading-icon.sh` draws it again when the icon changes. An iPhone stays upright. On its side one panel of tools fits beside the image, but the image keeps about a third of the screen, too little to judge a conversion while moving a slider. An iPad turns freely.

The iOS app is free to download, and one purchase in the app unlocks its full version for good. The app calls the full version Reversal Pro, so it has one name on the start screen, in the sheet and in the store. There's no subscription, and no second purchase. The free version converts without limits: every control, the DNG at full size, and a save of as many frames as are selected, so the conversion can be judged on one's own film before paying. It leaves out what working through whole rolls leans on: importing a folder or a card, working on a folder in place, and rolls of more than 10 scans. Scans reach the free version from Files, as files, from the photo library, and as raw files that another app opens in Reversal. Settings are saved next to the user's own scans only where a folder is used in place, so the free version keeps them in the roll inside the app with no rule of its own. The count is a limit on a roll, not on one import: with a limit on each import, a roll could grow ten at a time and its DNGs leave the app in one export. An import that would take a roll past 10 is refused, counting only the frames it would add, so importing again what's there isn't refused. The import itself knows a scan it has by its name and contents; the check, made before anything is read, goes by name and size, and a different scan of a name the roll has counts as the new frame it becomes. Photos go into one roll a day, so the photo picker lets only as many be chosen as that roll has room for, and the full version is offered before the picker when it's full. The limit is kept on imports and not on saving several DNGs, because imports happen in one place, the shell, which can refuse as the scans arrive. A limit on saving would need keeping in the page, in the shell and in the start screen's export of a roll, and a roll's DNGs are in Files either way. The limits mark what the full version is for, and aren't a lock: since the app's folder shows in Files, a folder put there by hand is listed as a roll and opens in the free version too, however many scans it holds. In the free version a finished save opens the share sheet by itself: with no folder used in place, the share sheet is how a DNG leaves the app, so it's the next step and needs no button. Only the iOS app has a free version. The command line, the web UI and the Mac app are whole.

What the free version leaves out stays on the start screen, each with a lock, and choosing one opens a sheet that says what was chosen, lists what the full version adds, and has Buy with the price and Restore Purchases, which app stores require so a purchase comes back after a new install. The sheet opens with the icon and the name over a piece of a negative at its own size, grain and all, dimmed and faded into the sheet so the words stay easy to read: it shows what the app works on. The welcome opens the same way, so the app's two sheets of its own look like one app's. A locked choice that brought the sheet up is named under the name. Buying has a panel of its own, headed by how it's paid for, one time, with a line under it that says the license is perpetual, that there's no subscription and what the price compares to, because that's what a buyer wants to know before the price, and in a list's footnote it was the smallest text on the sheet. A line in the author's own voice follows, asking for support: the app is one person's work, and says so where it asks for money. At the largest text sizes the icon gives its room to the words. The price comes from the App Store with the product, in the buyer's currency, and is written nowhere in the app. The sheet is the shell's and not the page's, because everything locked is on the start screen, which is up before any page is loaded. The start screen also has its own way to the sheet, with a line on what the free version does. The shell refuses where the action is, not only by marking the choice: the folder pickers don't open, a folder outside the app doesn't open even as the last one used, the photo picker stops at the room left in the day's roll, and an import that would take a roll past 10 scans, of a folder, or of files on storage that comes out, such as a card, doesn't start, whether picked in the app or opened from another one. The page learns from its shell that saves go straight to the share sheet, the way it learns the rest of what a shell does, and the shell says when that has changed. The share sheet comes by itself only when the save had no problems, so their list is read first, and only with the page in view, not over the start screen or a question; the toolbar still offers sharing in either case. Scans that arrived separately from refused ones are imported once the sheet is closed. A purchase that waits for approval, as with Ask to Buy, says so and unlocks when it's approved, also if the app isn't running then. A canceled purchase says nothing. Offline, the sheet says it couldn't reach the App Store and offers to try again; when the App Store answers but has no such product for sale, it says Reversal Pro isn't available right now, and what's already bought stays unlocked, since the system keeps purchases on the device. A refund locks the app again. The app keeps the last answer so that a launch doesn't wait for the App Store's, which corrects it a moment later.

| Part | Responsibility |
| --- | --- |
| `crates/reversal-core` | Decode, invert, render previews, write DNGs; no UI, servers or host SDKs |
| `crates/reversal-cli` | The `reversal` binary: `convert`, plus the `ui` server, batches and per-frame settings |
| `crates/reversal-cli/ui` | The web page, embedded in the binary |
| `packaging/macos` | The Swift window, icon and disk image build |
| `crates/reversal-ios` | The engine as a static library with a C interface, for the iOS app |
| `packaging/ios` | The iOS app: Xcode project, Swift shell and engine build script |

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
| DNG writing | Our own minimal writer, including lossless JPEG | No Adobe SDK in the product |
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

[How choices were tested](conversion-method.md#test-sets-and-reference-conversions) describes the Main set (the author's own scans, used for published examples), the Online set (scans shared without publication rights) and how the author curated the reference conversions.

- **Film:** slide film is out of scope. Film type detection was tested on two cameras and one light source each; black and white was checked by eye, with no reference conversions. Chromogenic black and white film is untested.
- **Cameras:** the starting gray curves and the crosstalk correction were fitted to scans from 27 cameras, most with one to five frames. Other cameras that LibRaw reads should open.
- **Full strips:** the centered area doesn't suit them, so set a custom measured area and crop there.
- **Film base:** detection reports no clear film on scans with little or no visible edge, and can miss an uneven one. Set a custom film base, or match it across the roll.
- **Metadata:** of the scan's EXIF, the DNG keeps the date, exposure and focal length. The camera's and lens's names, the location and the rest aren't copied. The date is when the film was scanned, not when the picture was taken: the one date LibRaw reads from the file, so a date edited into the scan afterwards may not be it. A value no tag holds is left out, such as an ISO above 65535, and so is the date of a Canon CRW, which LibRaw reads in a way that depends on the computer's time zone. A scan made in the hour that the clocks of the computer's time zone skip when summer time starts gets a date an hour off there.
- **Mac app:** Apple Silicon only, and it can't read DNGs with lossy JPEG compression.
- **iOS app:** it can't read DNGs with lossy JPEG compression either.

[GitHub issues](https://github.com/janwiktor/reversal/issues) track which of these may change.

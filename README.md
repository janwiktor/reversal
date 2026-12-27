<p align="center">
  <img src="docs/images/icon.png" width="128" height="128" alt="Reversal app icon">
</p>

<h1 align="center">Reversal</h1>

<p align="center">Film negative scans in, positive DNGs out.<br>On iPhone, iPad and Mac.</p>

<p align="center">
  <a href="https://apps.apple.com/app/id6833421903"><b>App Store</b></a> ·
  <a href="https://reversal.pro"><b>reversal.pro</b></a> ·
  <a href="https://github.com/janwiktor/reversal/releases/latest"><b>Mac app</b></a> ·
  <a href="#how-it-works"><b>How it works</b></a>
</p>

<p align="center">
  <img src="docs/images/ipad-landscape.webp" width="50%" alt="Reversal on an iPad in landscape: the frames list with a picture of each frame, a converted color negative, and the Setup and Develop controls">
  <img src="docs/images/ipad-portrait.webp" width="28%" alt="Reversal on an iPad in portrait: the image above the Develop and Setup controls">
  <img src="docs/images/iphone.webp" width="17%" alt="Reversal on an iPhone: the image above the Color panel, with Crop, Setup, Tone and Color in a bar at the bottom">
</p>

Reversal takes a RAW scan of a negative and writes a positive, losslessly compressed DNG. It bakes the inversion into the pixels but keeps them 16-bit, linear Rec.2020, so every RAW tool treats the file as an ordinary positive image.

Open it in a RAW editor of your choice, on mobile or desktop, with no plugins or color profiles to install. Your edits stay on the DNG, with no need to export massive TIFFs or lossy JPEGs for basic editing.

Aside from the apps, it comes with a CLI, using the same engine.

## Why I built this

### 🎯 Resolving two pain points

- Make editing film scans in RAW editors feel like any other photo. No profile mismatches, no inverted controls, while retaining the flexibility of RAW editing: parametric XMP-style settings, multiple variations without each being a heavy export to TIFF.
- Make the scanning workflow fully portable. Remove the back and forth between mobile and desktop.

I wanted a simple solution too: color-accurate film negative reversal, based on science from film scanners and labs.

### Principles

I care about creative people being able to mix and match whichever tools they like best, so this app is not going to be an all-in-one end-to-end studio for image processing. Instead:

#### 🧩 Modular app design

Color conversion core can drive a web, desktop, or mobile app, with device-appropriate GUIs each. Plug it into your mobile or desktop workflow, and continue editing in your preferred RAW editing tool.

#### 💨 Lightweight and fast

The right amount of software to do the job, with minimal but quality UI. Process a batch of scans quickly, then hand over.

## How it works

1. **Reads the RAW scan** through LibRaw, as linear camera data with no color rendering applied.
2. **Inverts in density.** It reads the film base from the unexposed edge of the film and subtracts it exactly, then finds how gray runs through the dye layers in each frame, so neutrals stay neutral from shadows to highlights. Color and exposure are measured on the center of the scan, 85% of each side by default, to stay clear of the holder and rebate. You can change the size or draw the area yourself.
3. **Detects color and black and white stocks** by how color channels move together. Black and white becomes one silver density, written gray, with black and white profiles. Setup shows the result and lets you choose the other.
4. **Writes a scene-linear positive:** a 16-bit LinearRaw DNG in linear Rec.2020, with spare highlight range that a RAW editor can recover.

Your source files are never altered. Each DNG stores its conversion settings in its metadata, and the web UI also saves them in a settings file next to the DNG, so a frame reopens as you left it.

## On iPhone and iPad

The app is on the [App Store](https://apps.apple.com/app/id6833421903), for iOS 17 or later. It isn't available in the EU yet, pending Apple's trader review.

It shows the same controls as on the Mac, laid out for the screen: on a phone, the image with one panel of tools under it. Scans reach it four ways:

- **Open a folder** in Files or on a card, and work on it in place.
- **Copy in** files or a folder, as a roll kept in the app.
- **Choose raw photos** from the photo library. Only raw photos come along, because a JPEG or HEIC of a negative has lost what the conversion measures.
- **Open raw files** in Reversal from another app.

After a save, the share button hands the DNGs to Photos, Files or another app. From iOS 26, a save can go on while the app is off screen as well. The start screen lists each roll and its size. You can rename a roll, share its DNGs or delete it.

The app is free and listed on the [App Store as Reversal Pro](https://apps.apple.com/app/id6833421903).

It has one in-app purchase, which unlocks batch workflows: importing an entire folder or a card, working on a folder in place, and processing rolls of more than 10 scans.

I decided to do this mostly in case it finds its way to studios or darkrooms where processing at scale happens, but I also priced it at the cost of a single roll of color film.

The free version will still give you full-resolution conversions, but if you enjoy the experience, I'd appreciate your support nevertheless!

## On Mac

The Mac app is on the [Releases](https://github.com/janwiktor/reversal/releases/latest) page, for Apple Silicon and macOS 13 or later. It is signed and notarized by Apple; the disk image of an older release that isn't explains how to open it the first time.

![Reversal on a Mac: the frames of a roll on the left, a converted color negative in the middle, and the Setup and Develop controls on the right](docs/images/screenshot.webp)

Choose a folder of scans. DNGs are saved to a `positives` folder inside it.

## Working through a roll

The controls work the same on every device. Each frame remembers its settings as you change them. Select several frames to save them together, each with its own settings; frames you haven't touched get the automatic conversion. Copy to selected gives the selected frames the open frame's tone and color, and leaves their crop, straightening and setup alone. If a save is interrupted, choose **Resume** to save the remaining frames or **Cancel** to clear the queue. Dismissing the message keeps the queue for the next time you open the roll, unless you start another save.

Hold the image to see the positive with your Setup and crop, before any Develop adjustments. Release to return to your edits. Hold the **Original negative** button or N to see the scan with the same framing.

Use **Undo** in the top bar or press ⌘Z or Ctrl+Z to take back the last edit on the open frame. A slider drag counts as one edit. You can switch frames and come back to undo more while the folder stays open. Copy to selected and Match film base affect multiple frames and can’t be undone.

Open **Crop** to crop, rotate, mirror or straighten the scan. For a full film strip, set a custom measured area around one picture, then choose **Measured area** in Crop.

Choose **Custom** to adjust the crop, film base or measured area. Drag inside the rectangle to move it, drag a handle to resize it, or drag outside to draw a new one. If the rectangle fills the scan or no film base was detected, drag anywhere on the image to draw. Choose **Done** to apply the rectangle or **Cancel** to keep the previous setting. **Show areas** displays the saved outlines as dashed lines.

### Matching a roll

Select the frames to match in **Frames**, or clear the selection to match the entire roll. Choose **Match film base…** in Setup. Review the readings and check the ones to use as references. One is enough. Every frame in the original selection gets the match, including frames with custom samples.

Matched frames have a third film base option, **Roll**. Switch to **Detect** or **Custom** on a frame and choose **Roll** again to return to the match. **Reset** beside **Show areas** removes matching from the entire roll after confirmation. A new match replaces the previous one. Frames outside the new selection return to their own film bases.

Keep `positives/roll.reversal.json` with the frame settings when moving a matched roll. If a match needs updating, choose **Measure Again** or **Reset Matching** when opening the roll. For older rolls you’ll need to review which frames to use as references. Both options keep Crop and Develop settings. Choose **Cancel** to leave the roll unchanged.

Each frame gets the shared base at its own shutter time, ISO and aperture. When no reference shows clear film, Reversal estimates the base from the thinnest film across the references. Each frame keeps its own measured area and Develop settings. On the command line, use `--roll` to match the inputs.

## Building from source

The command line and the local web UI build from source. On macOS with Homebrew:

```bash
brew install rustup libraw pkgconf
```

```bash
rustup default stable
```

```bash
cargo build --release
```

If `cargo` isn't found, add `/opt/homebrew/opt/rustup/bin` to your `PATH`.

### Web UI

The page the apps show, served on your own machine. Open it on a folder; it runs locally by default at http://127.0.0.1:8787, and saves DNGs to a `positives` folder inside that folder.

```bash
./target/release/reversal ui path/to/scans
```

### Command line

```bash
./target/release/reversal convert scan.NEF --flip --rotate 3 --crop-area
```

| Option | What it does |
| --- | --- |
| `--exposure`, `--contrast` | Tone, −100 to +100 |
| `--highlights`, `--shadows`, `--whites`, `--blacks` | Tone curve, −100 to +100. Saved in the profile, so the stored image keeps everything |
| `--film` | `auto` (default) detects each frame; `color` or `bw` converts every input as that |
| `--profile` | `neutral` (default), `flat` (low contrast, no clipping) or `hard` (more contrast). The DNG opens with this one and carries the others |
| `--temperature`, `--tint`, `--saturation` | Color, −100 to +100. Black and white ignores them |
| `--flip` | Mirror left-right, for scans made emulsion side up |
| `--rotate`, `--straighten` | Quarter turns (0–3), and straighten in degrees |
| `--area-percent` | Center size: the centered area where color and exposure are measured, default 85 |
| `--crop-area` | Crop to the measured area; the default keeps the entire scan |
| `--roll` | Measure one film base across the inputs and use it on each, at each frame's shutter time, ISO and aperture |
| `--compression` | `ljpeg` (default) or `none` |
| `-o` | Output file or folder; the default is `<name>-positive.dng` next to the input |

The DNG keeps the scan's date, exposure, focal length and file name. The camera's and lens's names aren't copied.

### Building the Mac app

You also need Xcode:

```bash
packaging/macos/build.sh
```

This writes a disk image to `dist/`.

### Building the iOS app

The app for iPhone and iPad needs Xcode on an Apple Silicon Mac, and Rust's iOS targets:

```bash
rustup target add aarch64-apple-ios aarch64-apple-ios-sim
```

```bash
open packaging/ios/Reversal.xcodeproj
```

Run it in a simulator from Xcode. The first build downloads and builds LibRaw, so it takes a few minutes. To run it on a device, name your development team in `packaging/ios/Local.xcconfig`, which stays out of git:

```
DEVELOPMENT_TEAM = ABCDE12345
```

## Status

Reversal is beta-ish, so expect some rough edges. Submit feedback via [GitHub issues](https://github.com/janwiktor/reversal/issues) and I will address it promptly.

- **Film:** color and black and white negatives, detected per frame. Slide film is out of scope for obvious reasons.
- **Cameras:** Color correction fitted to scans from 27 cameras and a range of film stocks.
- **Editors:** DNG rendering accuracy is compared against Adobe Camera Raw and Apple Photos only. Other tools and engines may display the output file differently.

### What's next

User feedback: feature ideas live in [GitHub issues](https://github.com/janwiktor/reversal/issues).

## Development

```bash
cargo test
```

```bash
cargo fmt && cargo clippy --all-targets -- -D warnings
```

`crates/reversal-core` is the conversion engine, with no UI. `crates/reversal-cli` holds the command line and the web UI, and `crates/reversal-ios` wraps the engine as a library for the iOS app. The Mac and iOS apps are in `packaging/`. See [AGENTS.md](AGENTS.md) for project conventions, and the [wiki](https://github.com/janwiktor/reversal/wiki) for how it works in detail and the evidence behind it. The wiki is generated from [`docs/`](docs), so changes go there.

## License

Copyright © 2026 Jan Ambroziewicz. Reversal is under the [Mozilla Public License 2.0](LICENSE), with no warranty. If you share a changed version, your changes to existing files stay open under the same license; new files of your own may be under other terms. The photos in the screenshots aren't covered by this license.

This product includes DNG technology under license by Adobe.

RAW decoding uses [LibRaw](https://www.libraw.org/), under the CDDL 1.0, with its source available. It's a system library when you build the command line from source, and built into the Mac and iOS apps. Each release includes the source of LibRaw and of the Rust crates in the app. LibRaw is copyright © 2008-2025 LibRaw LLC.

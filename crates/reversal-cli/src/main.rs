// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0. If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `reversal` — convert film negative scans to positive LinearRaw DNGs.

use std::path::{Path, PathBuf};
use std::time::Instant;

use clap::{Parser, Subcommand, ValueEnum};
use reversal_cli::{pipeline, ui};
use reversal_core::image::Rgb32;
use reversal_core::invert::{self, Adjust, Film, Hints, Settings};
use reversal_core::render::Look;

#[derive(Parser)]
#[command(
    name = "reversal",
    version = env!("REVERSAL_VERSION_LABEL"),
    long_version = concat!(
        env!("REVERSAL_VERSION_LABEL"),
        "\nCopyright (C) 2026 Jan Ambroziewicz\n",
        "Reversal is under the Mozilla Public License 2.0 <https://mozilla.org/MPL/2.0/>.\n",
        "Source code: <https://github.com/janwiktor/reversal>.\n",
        "There is NO WARRANTY, to the extent permitted by law.\n",
        "Uses LibRaw, Copyright (C) 2008-2025 LibRaw LLC, under the CDDL 1.0\n",
        "<https://opensource.org/license/cddl-1-0>. Its source code is available from\n",
        "<https://www.libraw.org/download>.\n",
        "Includes DNG technology under license by Adobe."
    ),
    about = "Convert film negative scans into positive raw DNGs"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Convert one or more raw scans to positive DNGs.
    Convert(ConvertArgs),
    /// Start the local web UI for a folder of scans.
    Ui {
        /// Folder of raw scans.
        dir: PathBuf,
        /// Port on 127.0.0.1; 0 picks a free one.
        #[arg(long, default_value_t = 8787)]
        port: u16,
        /// Exit when stdin closes. For an app that starts this as its engine.
        #[arg(long, hide = true)]
        exit_with_stdin: bool,
        /// A folder of license notices for the page to show. For an app that carries them.
        #[arg(long, hide = true)]
        notices: Option<PathBuf>,
    },
}

#[derive(Clone, Copy, ValueEnum)]
enum CompressionArg {
    Ljpeg,
    None,
}

#[derive(Clone, Copy, ValueEnum)]
enum LookArg {
    Neutral,
    Flat,
    #[value(alias = "vivid")]
    Hard,
}

#[derive(Clone, Copy, ValueEnum)]
enum FilmArg {
    Auto,
    Color,
    Bw,
}

#[derive(clap::Args)]
struct ConvertArgs {
    /// Raw files (NEF, CR2, ARW, DNG, …).
    #[arg(required = true)]
    inputs: Vec<PathBuf>,
    /// Output file (single input) or folder. Default: next to each input. An existing file
    /// is only replaced if Reversal wrote it.
    #[arg(short, long)]
    output: Option<PathBuf>,
    /// Exposure, −100…+100 (±3 stops).
    #[arg(long, default_value_t = 0.0, allow_hyphen_values = true)]
    exposure: f32,
    /// Contrast, −100…+100.
    #[arg(long, default_value_t = 0.0, allow_hyphen_values = true)]
    contrast: f32,
    /// Blacks, −100 (crush) … +100 (lift).
    #[arg(long, default_value_t = 0.0, allow_hyphen_values = true)]
    blacks: f32,
    /// Shadows, −100…+100.
    #[arg(long, default_value_t = 0.0, allow_hyphen_values = true)]
    shadows: f32,
    /// Highlights, −100…+100.
    #[arg(long, default_value_t = 0.0, allow_hyphen_values = true)]
    highlights: f32,
    /// Whites, −100 (recover clipped highlights) … +100 (clip sooner).
    #[arg(long, default_value_t = 0.0, allow_hyphen_values = true)]
    whites: f32,
    /// Film type: detected from each scan, or color or black and white negative.
    #[arg(long, value_enum, default_value_t = FilmArg::Auto)]
    film: FilmArg,
    /// Profile the DNG opens with; the others stay selectable in a raw editor.
    #[arg(long, value_enum, default_value_t = LookArg::Neutral)]
    profile: LookArg,
    /// Temperature, −100 (cooler) … +100 (warmer). Color film only, like tint and saturation.
    #[arg(long, default_value_t = 0.0, allow_hyphen_values = true)]
    temperature: f32,
    /// Tint, −100 (greener) … +100 (more magenta).
    #[arg(long, default_value_t = 0.0, allow_hyphen_values = true)]
    tint: f32,
    /// Saturation, −100 (black and white) … +100.
    #[arg(long, default_value_t = 0.0, allow_hyphen_values = true)]
    saturation: f32,
    /// Straighten, in degrees. Positive turns clockwise.
    #[arg(long, default_value_t = 0.0, allow_hyphen_values = true)]
    straighten: f32,
    /// Center size, in percent: the centered area where color and exposure are measured.
    #[arg(long, default_value_t = invert::DEFAULT_AREA_PERCENT)]
    area_percent: f32,
    /// Crop to the measured area. The default keeps the entire scan.
    #[arg(long)]
    crop_area: bool,
    /// Treat the inputs as one roll: measure one film base across them and use it on each, at
    /// each frame's shutter time, ISO and aperture.
    #[arg(long)]
    roll: bool,
    /// Mirror left-right, for scans made emulsion side up.
    #[arg(long)]
    flip: bool,
    /// Clockwise quarter turns (0–3), applied after mirroring.
    #[arg(long, default_value_t = 0)]
    rotate: u8,
    /// DNG compression: lossless JPEG, or none.
    #[arg(long, value_enum, default_value_t = CompressionArg::Ljpeg)]
    compression: CompressionArg,
}

fn main() {
    let cli = Cli::parse();
    let result = match cli.command {
        Command::Convert(args) => convert(args),
        Command::Ui {
            dir,
            port,
            exit_with_stdin,
            notices,
        } => ui::serve(dir, port, exit_with_stdin, notices),
    };
    if let Err(e) = result {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}

/// Decodes one input, naming it in the error, since a run can have many.
fn decode_input(input: &Path) -> Result<Rgb32, String> {
    decode_with_capture(input).map(|(scan, _)| scan)
}

/// [`decode_input`], and how the camera exposed the scan.
fn decode_with_capture(input: &Path) -> Result<(Rgb32, invert::Capture), String> {
    reversal_core::decode::decode_with_capture(input)
        .map_err(|e| format!("{}: {e}", input.display()))
}

/// What to say about a frame converted with a film base that is only a guess: the conversion
/// goes ahead, as it does in the web UI, which shows the same advice in Setup.
fn guessed_base_warning(input: &Path) -> String {
    format!(
        "warning: {}: no clear film detected, so the film base is a guess. Convert the roll \
         together with --roll, or draw the film base in the web UI",
        input.display()
    )
}

fn convert(args: ConvertArgs) -> Result<(), Box<dyn std::error::Error>> {
    let adjust = Adjust {
        exposure: args.exposure,
        contrast: args.contrast,
        blacks: args.blacks,
        shadows: args.shadows,
        highlights: args.highlights,
        whites: args.whites,
        look: match args.profile {
            LookArg::Neutral => Look::Neutral,
            LookArg::Flat => Look::Flat,
            LookArg::Hard => Look::Hard,
        },
        temperature: args.temperature,
        tint: args.tint,
        saturation: args.saturation,
        straighten: args.straighten,
        crop: None,
        flip_h: args.flip,
        rotate: args.rotate % 4,
    };
    let compression = match args.compression {
        CompressionArg::Ljpeg => reversal_core::dng::Compression::LosslessJpeg,
        CompressionArg::None => reversal_core::dng::Compression::None,
    };
    let outs = pipeline::output_paths(&args.inputs, args.output.as_deref())?;
    // A folder that isn't there would fail every file the same way, each after its whole
    // conversion, so it's said before any work.
    if let Some(missing) = outs.iter().map(|out| folder_of(out)).find(|f| !f.is_dir()) {
        let said = format!(
            "{} isn't a folder. Create it, or choose another output.",
            missing.display()
        );
        return Err(said.into());
    }
    let area_hints = Hints {
        film: match args.film {
            FilmArg::Auto => None,
            FilmArg::Color => Some(Film::Color),
            FilmArg::Bw => Some(Film::Bw),
        },
        area_percent: Some(args.area_percent),
        ..Hints::default()
    };
    // A file that fails doesn't stop the others. Each failure is said where it happens, and the
    // run ends with an error once the rest are done.
    let mut failed: Vec<&Path> = Vec::new();
    // With `--roll`, each input's film base from the roll: `None` for a file that couldn't be
    // read, which gets no say in the roll and isn't converted.
    let roll_bases: Option<Vec<Option<[f32; 3]>>> = args.roll.then(|| {
        let readings: Vec<Option<invert::FrameBase>> = args
            .inputs
            .iter()
            .map(|input| {
                read_roll_frame(input, args.straighten, &area_hints)
                    .map_err(|e| eprintln!("error: {e}"))
                    .ok()
            })
            .collect();
        let frames: Vec<invert::FrameBase> = readings.iter().flatten().copied().collect();
        // Frames with no clear film don't get a say, unless none has any.
        let mut voters: Vec<bool> = frames.iter().map(|f| f.found).collect();
        if !frames.is_empty() && !voters.contains(&true) {
            eprintln!(
                "warning: no clear film detected on any frame, so the roll's film base is a guess, no darker than its thinnest film"
            );
            voters.fill(true);
        }
        let read: Vec<bool> = readings.iter().map(Option::is_some).collect();
        bases_by_input(
            &read,
            invert::roll_bases(&frames, &voters).unwrap_or_default(),
        )
    });
    for (i, (input, out)) in args.inputs.iter().zip(&outs).enumerate() {
        let base_rgb = match &roll_bases {
            Some(bases) => match bases[i] {
                Some(base) => Some(base),
                // Its failure was said when the roll was read.
                None => {
                    failed.push(input);
                    continue;
                }
            },
            None => None,
        };
        let hints = Hints {
            base_rgb,
            ..area_hints.clone()
        };
        let frame = Frame {
            input,
            out,
            hints,
            adjust: &adjust,
            crop_area: args.crop_area,
            compression,
        };
        match convert_frame(&frame) {
            Ok(done) => println!("{done}"),
            Err(e) => {
                eprintln!("error: {e}");
                failed.push(input);
            }
        }
    }
    match failures(&failed, args.inputs.len()) {
        Some(summary) => Err(summary.into()),
        None => Ok(()),
    }
}

/// The folder a file is in, also for a name with no folder in front of it.
fn folder_of(file: &Path) -> &Path {
    match file.parent() {
        Some(folder) if !folder.as_os_str().is_empty() => folder,
        _ => Path::new("."),
    }
}

/// A roll's film bases, which come one for each frame that was read, in order, set against
/// the run's inputs: `read` says for each input whether it was. An input that wasn't gets none.
fn bases_by_input<T>(read: &[bool], bases: Vec<T>) -> Vec<Option<T>> {
    let mut bases = bases.into_iter();
    read.iter()
        .map(|&read| if read { bases.next() } else { None })
        .collect()
}

/// One input of a run, with what converts it.
struct Frame<'a> {
    input: &'a Path,
    out: &'a Path,
    hints: Hints,
    adjust: &'a Adjust,
    crop_area: bool,
    compression: reversal_core::dng::Compression,
}

/// What one frame says about its roll's film base.
fn read_roll_frame(
    input: &Path,
    straighten: f32,
    hints: &Hints,
) -> Result<invert::FrameBase, String> {
    let (scan, capture) = decode_with_capture(input)?;
    let small = invert::analysis_image(&scan).straighten(straighten);
    let reading = invert::read_base(&small, hints);
    Ok(invert::FrameBase {
        base_rgb: reading.rgb,
        found: reading.found,
        picture: reading.picture,
        capture,
    })
}

/// Converts one input and writes its DNG. Returns the line that reports it.
fn convert_frame(frame: &Frame) -> Result<String, String> {
    let (input, out) = (frame.input, frame.out);
    let t = Instant::now();
    let scan = decode_input(input)?;
    // Measured as it will be seen, the same way the web UI does it.
    let small = invert::analysis_image(&scan).straighten(frame.adjust.straighten);
    let (estimate, reading) = invert::measure_frame(&small, &frame.hints, None);
    // A roll's base comes from its other frames, and says so itself when it's a guess.
    if frame.hints.base_rgb.is_none() && !reading.base_found {
        eprintln!("{}", guessed_base_warning(input));
    }
    let mut settings = Settings::new(estimate, frame.adjust.clone());
    settings.hints = frame.hints.clone();
    if frame.crop_area {
        settings.adjust.crop = Some(settings.estimate.area);
    }
    let bytes = pipeline::export(input, scan, &settings, frame.compression, out)
        .map_err(|e| format!("{}: can't write {}: {e}", input.display(), out.display()))?;
    let film = match settings.estimate.film {
        Film::Color => "color",
        Film::Bw => "black and white",
    };
    Ok(format!(
        "{} -> {} ({film}, {:.1} MB, {:.1} s)",
        input.display(),
        out.display(),
        bytes as f64 / 1e6,
        t.elapsed().as_secs_f64()
    ))
}

/// The error a run ends with when some of its inputs failed, naming them: the rest were
/// converted, and a script still has to see that the run wasn't whole.
fn failures(failed: &[&Path], total: usize) -> Option<String> {
    if failed.is_empty() {
        return None;
    }
    let names: Vec<String> = failed.iter().map(|f| f.display().to_string()).collect();
    Some(format!(
        "{} of {total} files failed: {}",
        failed.len(),
        names.join(", ")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rolls_bases_go_to_the_inputs_that_were_read() {
        // The second and the last of five couldn't be read: the three bases are the first,
        // third and fourth inputs'.
        let read = [true, false, true, true, false];
        assert_eq!(
            bases_by_input(&read, vec!['a', 'b', 'c']),
            [Some('a'), None, Some('b'), Some('c'), None]
        );
        // No roll base could be made: every input goes without.
        assert_eq!(bases_by_input::<char>(&[true, true], vec![]), [None, None]);
        assert_eq!(bases_by_input::<char>(&[], vec![]), []);
    }

    #[test]
    fn a_file_named_alone_is_in_the_folder_the_run_started_in() {
        assert_eq!(folder_of(Path::new("x.dng")), Path::new("."));
        assert_eq!(folder_of(Path::new("out/x.dng")), Path::new("out"));
    }

    #[test]
    fn a_run_without_failures_ends_well_and_one_with_them_names_each() {
        assert_eq!(failures(&[], 3), None);
        let failed = [Path::new("a.NEF"), Path::new("roll/c.NEF")];
        assert_eq!(
            failures(&failed, 3).unwrap(),
            "2 of 3 files failed: a.NEF, roll/c.NEF"
        );
    }
}

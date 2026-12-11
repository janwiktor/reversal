// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0. If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Runs the `reversal` binary on scans the tests write themselves: small linear DNGs from our
//! own writer, which LibRaw reads back as it reads a camera's.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use reversal_core::dng::{self, Compression, DngOptions};
use reversal_core::image::Rgb32;
use reversal_core::invert::{Film, ANALYSIS_FACTOR};
use reversal_core::render::{self, Look, Tone};

/// Orange film base, as linear transmittance.
const FILM_BASE: [f32; 3] = [0.8, 0.5, 0.25];
/// The size the film base detection sees, after the scan is averaged down for measuring.
const MEASURED_WIDTH: usize = 400;
const MEASURED_HEIGHT: usize = 300;

/// A folder of its own for one test, removed when the test ends.
struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("reversal-cli-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        TempDir(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Writes a scan whose density above base, at each pixel the measuring sees, is `density(x, y)`
/// in all three channels: T = T_base · 10^-D.
fn write_scan(path: &Path, density: impl Fn(usize, usize) -> f32) {
    let (w, h) = (
        MEASURED_WIDTH * ANALYSIS_FACTOR,
        MEASURED_HEIGHT * ANALYSIS_FACTOR,
    );
    let mut scan = Rgb32::new(w, h);
    for y in 0..h {
        for x in 0..w {
            let d = density(x / ANALYSIS_FACTOR, y / ANALYSIS_FACTOR);
            let i = (y * w + x) * 3;
            // The writer stores frame white under full scale; undo that, so the file holds the
            // transmittance itself.
            let rgb = FILM_BASE.map(|base| base * 10f32.powf(-d) * dng::STORED_MAX);
            scan.data[i..i + 3].copy_from_slice(&rgb);
        }
    }
    let opts = DngOptions {
        compression: Compression::None,
        profile: render::profile(Look::Neutral, Tone::default(), Film::Color),
        extra_profiles: vec![],
        xmp: None,
        software: "test",
        source: dng::Source::default(),
    };
    std::fs::write(path, dng::encode(&scan, &opts)).unwrap();
}

/// Clear film around a picture with a gradient, as a holder that shows the film's edge gives.
fn with_clear_film(x: usize, y: usize) -> f32 {
    if (40..360).contains(&x) && (30..270).contains(&y) {
        0.2 + 0.8 * (x - 40) as f32 / 320.0
    } else {
        0.0
    }
}

/// Picture to every edge, as a holder cut tight to the frame shows it.
fn picture_only(x: usize, y: usize) -> f32 {
    0.2 + ((x * 7 + y * 13) % 11) as f32 * 0.08
}

fn reversal(args: &[&str], inputs: &[&Path]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_reversal"))
        .arg("convert")
        .args(args)
        .args(inputs)
        .output()
        .unwrap()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

#[test]
fn a_guessed_film_base_is_said_and_a_found_one_isnt() {
    let dir = TempDir::new("guess");
    let (clear, tight) = (dir.0.join("clear.dng"), dir.0.join("tight.dng"));
    write_scan(&clear, with_clear_film);
    write_scan(&tight, picture_only);

    let output = reversal(&[], &[&clear, &tight]);
    assert!(output.status.success(), "{}", stderr(&output));
    let said = stderr(&output);
    assert!(said.contains("tight.dng: no clear film detected"), "{said}");
    assert!(!said.contains("clear.dng"), "{said}");
    // The guess still converts, as in the web UI.
    assert!(dir.0.join("tight-positive.dng").is_file());
    assert!(dir.0.join("clear-positive.dng").is_file());
}

#[test]
fn a_roll_says_its_own_and_not_each_frames() {
    let dir = TempDir::new("roll");
    let (clear, tight) = (dir.0.join("clear.dng"), dir.0.join("tight.dng"));
    write_scan(&clear, with_clear_film);
    write_scan(&tight, picture_only);

    // The frame with clear film gives the roll its base, so the other isn't a guess.
    let output = reversal(&["--roll"], &[&clear, &tight]);
    assert!(output.status.success(), "{}", stderr(&output));
    assert!(
        !stderr(&output).contains("no clear film"),
        "{}",
        stderr(&output)
    );

    // A roll with no clear film on any frame says so once, for the roll, and not again for
    // each frame.
    let other = dir.0.join("other.dng");
    write_scan(&other, |x, y| picture_only(x + 3, y + 5));
    let output = reversal(&["--roll"], &[&tight, &other]);
    assert!(output.status.success(), "{}", stderr(&output));
    let said = stderr(&output);
    assert_eq!(said.matches("no clear film").count(), 1, "{said}");
    assert!(said.contains("on any frame"), "{said}");
    assert!(
        !said.contains("tight.dng") && !said.contains("other.dng"),
        "{said}"
    );
}

#[test]
fn a_file_that_fails_is_named_and_the_others_still_convert() {
    let dir = TempDir::new("failures");
    let (first, bad, last) = (
        dir.0.join("first.dng"),
        dir.0.join("bad.dng"),
        dir.0.join("last.dng"),
    );
    write_scan(&first, with_clear_film);
    std::fs::write(&bad, b"not a raw file").unwrap();
    write_scan(&last, with_clear_film);

    let output = reversal(&[], &[&first, &bad, &last]);
    assert!(!output.status.success());
    let said = stderr(&output);
    assert!(said.contains("bad.dng: can't read this raw file"), "{said}");
    assert!(said.contains("1 of 3 files failed: "), "{said}");
    assert!(dir.0.join("first-positive.dng").is_file());
    assert!(dir.0.join("last-positive.dng").is_file());
    assert!(!dir.0.join("bad-positive.dng").exists());
}

#[test]
fn an_output_folder_that_isnt_there_stops_the_run_before_any_work() {
    let dir = TempDir::new("no-folder");
    let (first, last) = (dir.0.join("first.dng"), dir.0.join("last.dng"));
    write_scan(&first, with_clear_film);
    write_scan(&last, with_clear_film);
    let missing = dir.0.join("not/there");

    let output = reversal(&["-o", missing.to_str().unwrap()], &[&first, &last]);
    assert!(!output.status.success());
    let said = stderr(&output);
    // Said once, for the folder, and not once for each file after converting it.
    assert!(said.contains("isn't a folder"), "{said}");
    assert!(!said.contains("files failed"), "{said}");
    assert!(output.stdout.is_empty());
    assert!(!missing.exists());
}

#[test]
fn a_roll_goes_on_without_a_file_that_fails() {
    let dir = TempDir::new("roll-failures");
    let (clear, bad, tight) = (
        dir.0.join("clear.dng"),
        dir.0.join("bad.dng"),
        dir.0.join("tight.dng"),
    );
    write_scan(&clear, with_clear_film);
    std::fs::write(&bad, b"not a raw file").unwrap();
    write_scan(&tight, picture_only);

    let output = reversal(&["--roll"], &[&clear, &bad, &tight]);
    assert!(!output.status.success());
    let said = stderr(&output);
    // Said once, where the roll was read, and counted once at the end.
    assert_eq!(
        said.matches("can't read this raw file").count(),
        1,
        "{said}"
    );
    assert!(said.contains("1 of 3 files failed: "), "{said}");
    assert!(dir.0.join("clear-positive.dng").is_file());
    assert!(dir.0.join("tight-positive.dng").is_file());
}

#[test]
fn a_run_where_every_file_fails_writes_nothing() {
    let dir = TempDir::new("all-fail");
    let bad = dir.0.join("bad.dng");
    std::fs::write(&bad, b"not a raw file").unwrap();
    for args in [&[][..], &["--roll"][..]] {
        let output = reversal(args, &[&bad]);
        assert!(!output.status.success());
        assert!(
            stderr(&output).contains("1 of 1 files failed: "),
            "{}",
            stderr(&output)
        );
        assert!(!dir.0.join("bad-positive.dng").exists());
    }
}

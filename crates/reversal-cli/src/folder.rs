// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0. If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A folder of scans: which frames it holds, where their results and settings go.

use std::collections::{HashMap, HashSet};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use reversal_core::dng::Compression;
use reversal_core::image::{NRect, Rgb32};
use reversal_core::invert::{self, Adjust, Film, Hints, RollMatch, Settings, MODEL_VERSION};
use serde::{Deserialize, Serialize};

use crate::batch::lock;
use crate::pipeline;

pub(crate) mod migration;
use migration::{MatchSettings, MatchedBase, Sample};

/// What `convert` writes next to the scans; these are results, not frames to invert.
const POSITIVE_SUFFIX: &str = "-positive.dng";
const RAW_EXTENSIONS: &[&str] = &[
    "nef", "nrw", "cr2", "cr3", "arw", "raf", "rw2", "orf", "pef", "srw", "dng",
];

/// Whether a file of this name is a frame to invert.
pub fn is_scan_name(name: &str) -> bool {
    let ext = Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("");
    RAW_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str())
        && !name.to_ascii_lowercase().ends_with(POSITIVE_SUFFIX)
}

pub struct Folder {
    pub dir: PathBuf,
    out_dir: PathBuf,
    /// Held while changing a sidecar: the page and background work both do.
    sidecars: Mutex<()>,
    /// Frames whose matches couldn't be checked when this roll opened.
    unchecked: OnceLock<HashSet<String>>,
    /// Held while changing the list of frames still to save.
    saving: Mutex<()>,
}

/// Copy checks all settings before writing. A write failure can leave earlier
/// frames updated, so report how far it got along with the original error.
#[derive(Debug, PartialEq)]
pub struct CopyError {
    pub file: Option<String>,
    pub copied: usize,
    pub message: String,
}

impl CopyError {
    fn new(file: Option<&str>, copied: usize, error: impl ToString) -> Self {
        Self {
            file: file.map(str::to_owned),
            copied,
            message: error.to_string(),
        }
    }
}

/// The frames of a save that are still to be written, kept next to the DNGs while it runs. A
/// save that was cut short, by the app being closed or the device needing a rest, leaves it
/// behind, and the page offers to finish.
const SAVING_LIST: &str = ".reversal-saving.json";

/// Keep only settings until the entire roll is ready, so a long roll doesn't
/// hold every scan's analysis image in memory at once.
pub struct RollFrame {
    file: String,
    before: Option<Vec<u8>>,
    after: Vec<u8>,
}

/// The local choice under a match. Detect or Custom chosen since matching
/// takes precedence. An earlier roll value never votes in a new match.
fn local_base(hints: &Hints, roll: Option<RollMatch>) -> Option<NRect> {
    hints.base.or_else(|| {
        hints.base_rgb?;
        roll?.custom
    })
}

fn set_roll_base(settings: &mut Settings, rgb: [f32; 3], small: &Rgb32) {
    let custom = local_base(&settings.hints, settings.roll);
    settings.roll = Some(RollMatch { rgb, custom });
    settings.hints.base = None;
    settings.hints.base_rgb = Some(rgb);
    let straight = small.straighten(settings.adjust.straighten);
    let film = Some(settings.estimate.film);
    settings.estimate = invert::measure_frame(&straight, &settings.hints, film).0;
}

/// Where a frame's film base came from.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BaseSource {
    /// Picked by hand.
    Picked,
    /// Detected on clear film.
    Detected,
    /// No clear film was found.
    Unsure,
}

/// What one frame's film base reads, for the user to review before a roll uses it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RollReading {
    pub file: String,
    pub base_rgb: [f32; 3],
    pub source: BaseSource,
    #[serde(default)]
    pub sample: Sample,
    /// [`invert::BaseReading::picture`].
    pub picture: Option<[f32; 3]>,
    pub capture: invert::Capture,
}

impl RollReading {
    pub fn frame_base(&self) -> invert::FrameBase {
        invert::FrameBase {
            base_rgb: self.base_rgb,
            found: self.source != BaseSource::Unsure,
            picture: self.picture,
            capture: self.capture,
        }
    }
}

/// Where a frame stands, as the frame list shows it.
pub struct FrameState {
    /// A DNG of this frame exists.
    pub saved: bool,
    /// The settings differ from that DNG's, or from the automatic ones if there is none.
    pub edited: bool,
    /// The film type, film base or measured area were set by hand.
    pub manual_setup: bool,
    /// The roll is available even when a local source is active.
    pub(crate) matched: Option<MatchedBase>,
    pub(crate) inaccessible: bool,
}

/// The parts of a sidecar that are the user's, readable from any model version.
#[derive(serde::Deserialize, Default)]
struct SavedChoices {
    #[serde(default)]
    model: u32,
    /// Copy can update Develop without decoding the scan or replacing its measurements.
    #[serde(default)]
    develop_model: Option<u32>,
    #[serde(default)]
    hints: Hints,
    #[serde(default)]
    adjust: Adjust,
    #[serde(default)]
    custom_crop: Option<NRect>,
    #[serde(default)]
    roll: Option<RollMatch>,
    /// Reset defers measurement until the scan is needed. Remember the film type
    /// without turning a detected type into a manual choice.
    #[serde(default)]
    deferred_film: Option<Film>,
    /// None until the frame is measured.
    #[serde(default)]
    estimate: Option<SavedEstimate>,
}

impl SavedChoices {
    fn matched_base(&self) -> Option<MatchedBase> {
        let roll = self.roll.or_else(|| earlier_roll(&self.hints))?;
        Some(MatchedBase {
            rgb: roll.rgb,
            active: self.hints.base_rgb.filter(|_| self.hints.base.is_none()),
        })
    }
}

/// A damaged scan mustn't keep the rest of the roll from opening. Restore the
/// local choice from the sidecar alone, preserving edits and unknown fields.
fn reset_match(bytes: &[u8]) -> serde_json::Result<Vec<u8>> {
    let choices: SavedChoices = serde_json::from_slice(bytes)?;
    let mut saved: serde_json::Map<String, serde_json::Value> = serde_json::from_slice(bytes)?;
    let base = local_base(&choices.hints, choices.roll);
    let hints = saved
        .entry("hints")
        .or_insert_with(|| serde_json::json!({}))
        .as_object_mut()
        .ok_or_else(|| {
            <serde_json::Error as serde::de::Error>::custom("expected a hints object")
        })?;
    hints.insert("base".into(), serde_json::to_value(base)?);
    hints.insert("base_rgb".into(), serde_json::Value::Null);
    saved.remove("roll");
    saved.remove("estimate");
    if let Some(estimate) = choices.estimate {
        saved.insert("deferred_film".into(), serde_json::to_value(estimate.film)?);
    }
    serde_json::to_vec_pretty(&saved)
}

/// Keep the measurement model intact when an edit updates just the saved choices.
fn mark_develop_current(saved: &mut serde_json::Value) {
    if saved["model"] != MODEL_VERSION
        && (!saved["estimate"].is_null() || !saved["deferred_film"].is_null())
    {
        saved["develop_model"] = serde_json::json!(MODEL_VERSION);
    }
}

/// A sidecar's text with its adjustments given the tone of `from`, and its color too if
/// `color`. It's changed as JSON, and only in the adjustments that differ: whatever else it
/// holds stays, also what another version of the model put there. The caller has already
/// backed up invalid settings and supplied None in their place.
fn develop_copied(
    stored: Option<&[u8]>,
    from: &Adjust,
    color: bool,
) -> serde_json::Result<Vec<u8>> {
    use serde_json::Value;
    let mut saved = match stored {
        Some(bytes) => serde_json::from_slice::<Value>(bytes)?,
        None => serde_json::json!({ "model": MODEL_VERSION }),
    };
    let own: Adjust = saved
        .get("adjust")
        .and_then(|adjust| serde_json::from_value(adjust.clone()).ok())
        .unwrap_or_default();
    let before = serde_json::to_value(&own)?;
    let after = serde_json::to_value(own.with_develop_of(from, color))?;
    if before != after {
        mark_develop_current(&mut saved);
    }
    match saved.get_mut("adjust").and_then(Value::as_object_mut) {
        Some(adjust) => {
            for (name, value) in after.as_object().into_iter().flatten() {
                if before.get(name) != Some(value) {
                    adjust.insert(name.clone(), value.clone());
                }
            }
        }
        None => saved["adjust"] = after,
    }
    serde_json::to_vec_pretty(&saved)
}

/// The film type a sidecar converts as: it can change with no choice in the hints, when a frame
/// goes back to the detected type.
#[derive(serde::Deserialize, Default)]
struct SavedEstimate {
    #[serde(default)]
    film: Film,
}

// Opening a frame and deciding whether its settings need a backup must agree.
// A current measurement needs the full estimate, while old ones are replaced.
enum Stored {
    Measured(Settings),
    Choices(SavedChoices),
}

fn decode_settings(bytes: &[u8]) -> serde_json::Result<Stored> {
    // Serde also accepts positional arrays for structs, but sidecars are JSON objects.
    if bytes.iter().find(|b| !b.is_ascii_whitespace()) != Some(&b'{') {
        return Err(serde::de::Error::custom("expected a settings object"));
    }
    let choices: SavedChoices = serde_json::from_slice(bytes)?;
    if choices.estimate.is_some() && choices.model == MODEL_VERSION {
        serde_json::from_slice(bytes).map(Stored::Measured)
    } else {
        Ok(Stored::Choices(choices))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SettingsWarning {
    Invalid,
    Older,
    Newer,
}

impl SettingsWarning {
    pub fn message(self) -> &'static str {
        match self {
            Self::Invalid => "Could not read saved settings on this frame. Using defaults",
            Self::Older => {
                "Develop settings come from an older version of Reversal. Check your adjustments."
            }
            Self::Newer => {
                "Develop settings come from a newer version of Reversal. Check your adjustments."
            }
        }
    }
}

/// Older sidecars hold a matched film base only as the active choice, sometimes under a
/// custom sample. Keep both available until the user switches.
fn earlier_roll(hints: &Hints) -> Option<RollMatch> {
    hints.base_rgb.map(|rgb| RollMatch {
        rgb,
        custom: hints.base,
    })
}

/// Settings from a sidecar, for a frame with analysis image `small` and automatic settings
/// `auto`. Anything the user should know about the result comes back as a warning.
pub fn saved_settings(
    sidecar: &[u8],
    auto: &Settings,
    small: &Rgb32,
) -> (Settings, Option<SettingsWarning>) {
    let choices = match decode_settings(sidecar) {
        Ok(Stored::Measured(saved)) => {
            let roll = saved.roll.or(earlier_roll(&saved.hints));
            return (Settings { roll, ..saved }, None);
        }
        Ok(Stored::Choices(choices)) => choices,
        Err(_) => return (auto.clone(), Some(SettingsWarning::Invalid)),
    };
    let develop_model = choices.develop_model.unwrap_or(choices.model);
    let warning = match develop_model.cmp(&MODEL_VERSION) {
        _ if choices.estimate.is_none() && choices.deferred_film.is_none() => None,
        std::cmp::Ordering::Less => Some(SettingsWarning::Older),
        std::cmp::Ordering::Greater => Some(SettingsWarning::Newer),
        std::cmp::Ordering::Equal => None,
    };
    // An older model's measurements mean nothing now, and a sidecar that holds only choices,
    // as [`Folder::copy_develop`] writes for a frame that was never opened, has none: measure,
    // and keep the user's choices.
    let straight = small.straighten(choices.adjust.straighten);
    let keep = choices
        .deferred_film
        .filter(|_| choices.model == MODEL_VERSION);
    let mut settings = Settings::new(
        invert::measure_frame(&straight, &choices.hints, keep).0,
        choices.adjust,
    );
    settings.roll = choices.roll.or(earlier_roll(&choices.hints));
    settings.hints = choices.hints;
    settings.custom_crop = choices.custom_crop;
    (settings, warning)
}

/// A frame's settings: from its sidecar, or the automatic ones if it has none.
fn settings_from(sidecar: Option<&[u8]>, small: &Rgb32) -> (Settings, Option<SettingsWarning>) {
    let auto = Settings::new(
        invert::estimate_on(small, &Hints::default()),
        Adjust::default(),
    );
    match sidecar {
        Some(bytes) => saved_settings(bytes, &auto, small),
        None => (auto, None),
    }
}

fn settings_json(settings: &Settings) -> Vec<u8> {
    serde_json::to_vec_pretty(settings).expect("settings serialize")
}

/// A scan's name without its extension, in lower case: scans that share it would share a
/// DNG's name.
fn lowercase_stem(file: &str) -> String {
    let stem = Path::new(file).file_stem().unwrap_or_default();
    stem.to_string_lossy().to_ascii_lowercase()
}

/// The scans in a folder as they were when it was read: see [`Folder::listing`].
pub struct Listing<'a> {
    folder: &'a Folder,
    /// Sorted by name.
    files: Vec<String>,
    /// How many scans have each [`lowercase_stem`].
    sharing_stem: HashMap<String, usize>,
}

impl Listing<'_> {
    pub fn files(&self) -> &[String] {
        &self.files
    }

    /// Only names listed in the folder are accepted (no path traversal).
    pub fn resolve(&self, file: &str) -> Result<PathBuf, (u16, String)> {
        if self
            .files
            .binary_search_by(|f| f.as_str().cmp(file))
            .is_ok()
        {
            Ok(self.folder.dir.join(file))
        } else {
            Err((404, format!("file not found: {file}")))
        }
    }

    /// The usual `<stem>-positive.dng`, or the full file name if another scan shares the stem.
    pub fn output_path(&self, file: &str) -> PathBuf {
        let sharing = self.sharing_stem.get(&lowercase_stem(file));
        self.folder
            .out_dir
            .join(if sharing.is_some_and(|&count| count > 1) {
                format!("{file}-positive.dng")
            } else {
                pipeline::output_name(Path::new(file))
            })
    }

    pub fn frame_state(&self, file: &str) -> FrameState {
        let choices = |bytes: Option<Vec<u8>>| -> SavedChoices {
            bytes
                .and_then(|bytes| serde_json::from_slice(&bytes).ok())
                .unwrap_or_default()
        };
        let saved = self.output_path(file).is_file();
        let sidecar = self.folder.read_sidecar(file);
        let inaccessible = sidecar.is_err();
        let now = choices(sidecar.ok().flatten());
        let before = if saved {
            choices(std::fs::read(self.folder.in_dng(file)).ok())
        } else {
            SavedChoices::default()
        };
        // A frame saved without ever being opened has no sidecar: it converts as whatever
        // it's detected as, which is what its DNG holds. And a DNG from before the record of
        // its settings was kept has no film to compare with. Neither is a change.
        let film = |choices: &SavedChoices| {
            choices
                .estimate
                .as_ref()
                .map(|e| e.film)
                .or(choices.deferred_film)
        };
        let another_film = saved
            && matches!((film(&now), film(&before)), (Some(now), Some(before)) if now != before);
        // An older match left its value under a custom sample, where it isn't used.
        let used = |choices: &SavedChoices| Hints {
            base_rgb: choices
                .hints
                .base_rgb
                .filter(|_| choices.hints.base.is_none()),
            ..choices.hints.clone()
        };
        FrameState {
            saved,
            edited: used(&now) != used(&before) || now.adjust != before.adjust || another_film,
            matched: now.matched_base(),
            inaccessible,
            manual_setup: now.hints.film.is_some()
                || now.hints.base.is_some()
                || now.hints.analysis.is_some()
                || now.hints.area_percent.is_some(),
        }
    }

    /// Frames a save was cut short before, that are still in the folder.
    pub fn unfinished_save(&self) -> Vec<String> {
        let left = self.folder.read_saving();
        left.into_iter()
            .filter(|f| self.resolve(f).is_ok())
            .collect()
    }
}

pub(crate) fn listing_error(error: io::Error) -> (u16, String) {
    (500, format!("Could not list files: {error}"))
}

impl Folder {
    pub fn new(dir: PathBuf) -> Self {
        Folder {
            out_dir: dir.join("positives"),
            dir,
            sidecars: Mutex::new(()),
            unchecked: OnceLock::new(),
            saving: Mutex::new(()),
        }
    }

    fn read_saving(&self) -> Vec<String> {
        let list = std::fs::read(self.out_dir.join(SAVING_LIST)).ok();
        list.and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    fn write_saving(&self, files: &[String]) -> std::io::Result<()> {
        let list = self.out_dir.join(SAVING_LIST);
        if files.is_empty() {
            return match std::fs::remove_file(list) {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                result => result,
            };
        }
        std::fs::create_dir_all(&self.out_dir)?;
        let json = serde_json::to_vec(files).expect("names serialize");
        reversal_core::write_atomic(&list, &json)
    }

    /// A save of `files` starts.
    pub fn saving_starts(&self, files: &[String]) {
        let _changing = lock(&self.saving);
        // A save still works where the list can't be written.
        let _ = self.write_saving(files);
    }

    /// The save is through with `file`, saved or failed.
    pub fn saving_reached(&self, file: &str) {
        let _changing = lock(&self.saving);
        let mut left = self.read_saving();
        if left.iter().any(|f| f == file) {
            left.retain(|f| f != file);
            let _ = self.write_saving(&left);
        }
    }

    /// Stop or Cancel discards only the list of remaining frames.
    pub fn saving_forgotten(&self) -> std::io::Result<()> {
        let _changing = lock(&self.saving);
        self.write_saving(&[])
    }

    /// Read the whole folder or fail. A partial list could miss a scan that
    /// shares an output name and make a save replace the wrong DNG.
    pub fn listing(&self) -> io::Result<Listing<'_>> {
        let mut files = Vec::new();
        let mut sharing_stem = HashMap::new();
        let mut inaccessible = None;
        for entry in std::fs::read_dir(&self.dir)? {
            let entry = entry?;
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            if !is_scan_name(&name) {
                continue;
            }
            // Reserve every scan name, even if a link is temporarily inaccessible.
            // A good scan with that stem still needs its own distinct output.
            *sharing_stem.entry(lowercase_stem(&name)).or_insert(0) += 1;
            match entry.path().metadata() {
                Ok(info) if info.is_file() => files.push(name),
                Ok(_) => {}
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(e) => inaccessible = Some(e),
            }
        }
        if files.is_empty() {
            if let Some(error) = inaccessible {
                return Err(error);
            }
        }
        files.sort();
        Ok(Listing {
            folder: self,
            files,
            sharing_stem,
        })
    }

    /// Only names listed in the folder are accepted (no path traversal).
    pub fn resolve(&self, file: &str) -> Result<PathBuf, (u16, String)> {
        self.listing().map_err(listing_error)?.resolve(file)
    }

    /// Keyed on the full file name: `a.NEF` and `a.DNG` are different frames.
    pub fn sidecar(&self, file: &str) -> PathBuf {
        let name = Path::new(file)
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        self.out_dir.join(format!("{name}.reversal.json"))
    }

    #[cfg(test)]
    pub fn output_path(&self, file: &str) -> PathBuf {
        self.listing().unwrap().output_path(file)
    }

    /// The settings a frame's DNG was written with.
    fn in_dng(&self, file: &str) -> PathBuf {
        self.sidecar(file).with_extension("in-dng.json")
    }

    #[cfg(test)]
    fn frame_state(&self, file: &str) -> FrameState {
        self.listing().unwrap().frame_state(file)
    }

    pub(crate) fn finish_opening(&self, unchecked: HashSet<String>) {
        let _ = self.unchecked.set(unchecked);
    }

    /// Access can return after opening. Only that frame needs checking, and
    /// only a stale match needs the user to reopen the roll.
    fn check_recovered_match(&self, file: &str, bytes: &[u8]) -> io::Result<()> {
        if !self
            .unchecked
            .get()
            .is_some_and(|files| files.contains(file))
        {
            return Ok(());
        }
        let matched = serde_json::from_slice::<SavedChoices>(bytes)
            .ok()
            .and_then(|choices| choices.matched_base());
        if let Some(base) = matched {
            if self.migration(vec![(file.to_string(), base)]).is_some() {
                return Err(io::Error::other(
                    "Reopen the roll to update this frame’s film base match",
                ));
            }
        }
        Ok(())
    }

    /// Only absence means a new frame. Never fall back to defaults for an access error.
    pub fn read_sidecar(&self, file: &str) -> io::Result<Option<Vec<u8>>> {
        let path = self.sidecar(file);
        match std::fs::read(&path) {
            Ok(bytes) => {
                self.check_recovered_match(file, &bytes)?;
                Ok(Some(bytes))
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound && !path.is_symlink() => {
                // A cached preview can outlive its volume. Defaults are safe only
                // while the scan is still there and its settings folder is reachable.
                if !self.dir.join(file).metadata()?.is_file()
                    || (self.out_dir.is_symlink() && !self.out_dir.is_dir())
                {
                    return Err(e);
                }
                Ok(None)
            }
            Err(e) => Err(e),
        }
    }

    /// Under the sidecar lock, before any replacement. Keep the original in place until
    /// both its backup and the new settings are written. Never reuse an earlier backup.
    fn settings_for_update(&self, file: &str) -> io::Result<Option<Vec<u8>>> {
        let Some(bytes) = self.read_sidecar(file)? else {
            return Ok(None);
        };
        if decode_settings(&bytes).is_ok() {
            return Ok(Some(bytes));
        }
        Self::backup(&self.sidecar(file), &bytes)?;
        Ok(None)
    }

    fn backup(path: &Path, bytes: &[u8]) -> io::Result<()> {
        let mut backup = path.with_extension("json.bak");
        let mut number = 1;
        loop {
            match std::fs::File::create_new(&backup) {
                Ok(mut out) => {
                    if let Err(e) = out.write_all(bytes).and_then(|_| out.sync_all()) {
                        drop(out);
                        let _ = std::fs::remove_file(backup);
                        return Err(e);
                    }
                    return Ok(());
                }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                    // A previous attempt can fail after making this exact backup.
                    if !backup.is_symlink()
                        && backup.is_file()
                        && std::fs::read(&backup).is_ok_and(|saved| saved == bytes)
                    {
                        return Ok(());
                    }
                    backup = path.with_extension(format!("json.bak.{number}"));
                    number += 1;
                }
                Err(e) => return Err(e),
            }
        }
    }

    pub fn save_settings(&self, file: &str, settings: &Settings) -> std::io::Result<()> {
        let _changing = lock(&self.sidecars);
        self.settings_for_update(file)?;
        self.write_settings(file, settings)
    }

    /// Keep a frame's adjustments and whatever is measured on disk: the page's measurements
    /// may be older, when a roll is rewriting them.
    pub fn save_adjustments(&self, file: &str, settings: &Settings) -> std::io::Result<()> {
        let _changing = lock(&self.sidecars);
        let Some(bytes) = self.settings_for_update(file)? else {
            return self.write_settings(file, settings);
        };
        let mut saved: serde_json::Value = serde_json::from_slice(&bytes)?;
        if saved["model"] != MODEL_VERSION {
            // Replace old measurements with the fresh ones from opening the frame.
            if !saved["estimate"].is_null() {
                return self.write_settings(file, settings);
            }
            // Reset removed the old measurement. Only a real edit clears the reminder.
            let previous: SavedChoices = serde_json::from_slice(&bytes)?;
            if previous.adjust != settings.adjust || previous.custom_crop != settings.custom_crop {
                mark_develop_current(&mut saved);
            }
        }
        // A late edit mustn't put back a match that Reset just removed.
        saved["adjust"] = serde_json::to_value(&settings.adjust)?;
        saved["custom_crop"] = serde_json::to_value(settings.custom_crop)?;
        self.write_sidecar(file, &serde_json::to_vec_pretty(&saved)?)
    }

    /// Give each of `files` the tone of `from`, and its color too if `color`, see
    /// [`Adjust::with_develop_of`], and say how many frames that was: a frame named twice is
    /// one. Everything else in a frame's sidecar stays as it is, see [`develop_copied`]. A
    /// frame with no sidecar gets one that holds only these choices, and is measured when
    /// it's next opened or saved: see [`saved_settings`].
    ///
    /// No settings are changed until every sidecar has been checked and any invalid
    /// ones backed up. A failed write names its frame and leaves earlier frames changed.
    pub fn copy_develop(
        &self,
        from: &Adjust,
        color: bool,
        files: &[String],
    ) -> Result<usize, CopyError> {
        let mut files: Vec<&String> = files.iter().collect();
        files.sort();
        files.dedup();
        if files.is_empty() {
            return Ok(0);
        }
        let _changing = lock(&self.sidecars);
        let mut sidecars = Vec::with_capacity(files.len());
        for file in &files {
            let path = self.sidecar(file);
            let stored = self
                .settings_for_update(file)
                .map_err(|e| CopyError::new(Some(file), 0, e))?;
            let copied = develop_copied(stored.as_deref(), from, color)
                .map_err(|e| CopyError::new(Some(file), 0, e))?;
            sidecars.push((file, path, copied));
        }
        std::fs::create_dir_all(&self.out_dir).map_err(|e| CopyError::new(None, 0, e))?;
        for (copied, (file, path, bytes)) in sidecars.into_iter().enumerate() {
            reversal_core::write_atomic(&path, &bytes)
                .map_err(|e| CopyError::new(Some(file), copied, e))?;
        }
        Ok(files.len())
    }

    fn write_settings(&self, file: &str, settings: &Settings) -> std::io::Result<()> {
        self.write_sidecar(file, &settings_json(settings))
    }

    fn write_sidecar(&self, file: &str, bytes: &[u8]) -> io::Result<()> {
        std::fs::create_dir_all(&self.out_dir)?;
        reversal_core::write_atomic(&self.sidecar(file), bytes)
    }

    fn roll_image(&self, file: &str) -> Result<(Rgb32, invert::Capture), String> {
        let input = self.resolve(file).map_err(|(_, message)| message)?;
        let (scan, capture) =
            reversal_core::decode::decode_with_capture(&input).map_err(|e| e.to_string())?;
        Ok((invert::analysis_image(&scan), capture))
    }

    /// The film base a frame gives on its own: the one picked on it, or the one detected.
    /// Any earlier roll base is left out. Changes nothing.
    pub fn read_roll_base(
        &self,
        file: &str,
        repeat: Option<Sample>,
    ) -> Result<RollReading, String> {
        let (small, capture) = self.roll_image(file)?;
        let sidecar = self
            .read_sidecar(file)
            .map_err(|e| format!("Could not access saved settings: {e}"))?;
        let (settings, _) = settings_from(sidecar.as_deref(), &small);
        let sample = repeat.unwrap_or_else(|| Sample {
            custom: local_base(&settings.hints, settings.roll),
            straighten: settings.adjust.straighten,
            analysis: settings.hints.analysis,
            area_percent: settings.hints.area_percent,
        });
        let small = small.straighten(sample.straighten);
        let reading = |base_rgb, source, picture| RollReading {
            file: file.to_string(),
            sample,
            base_rgb,
            source,
            picture,
            capture,
        };
        let hints = Hints {
            base: sample.custom,
            analysis: sample.analysis,
            area_percent: sample.area_percent,
            ..Hints::default()
        };
        if sample.custom.is_some() {
            return Ok(reading(
                invert::estimate_on(&small, &hints).base_rgb,
                BaseSource::Picked,
                None,
            ));
        }
        let detected = invert::read_base(&small, &hints);
        let source = match detected.found {
            true => BaseSource::Detected,
            false => BaseSource::Unsure,
        };
        Ok(reading(detected.rgb, source, detected.picture))
    }

    /// None restores the frame's own reading, both for Reset and when a
    /// replacement match covers fewer frames than the last one. Anything the user should
    /// know about the settings it starts from comes back as a warning.
    pub fn prepare_roll_frame(
        &self,
        file: &str,
        rgb: Option<[f32; 3]>,
        migrating: bool,
    ) -> Result<(RollFrame, Option<SettingsWarning>), String> {
        let before = self
            .read_sidecar(file)
            .map_err(|e| format!("Could not access saved settings: {e}"))?;
        let (after, warning) = if let Some(rgb) = rgb {
            let (small, _) = self.roll_image(file)?;
            let (mut settings, warning) = settings_from(before.as_deref(), &small);
            // Updating an existing match must not switch a local choice back to Roll.
            if migrating && (settings.hints.base.is_some() || settings.hints.base_rgb.is_none()) {
                let custom = settings
                    .hints
                    .base
                    .or_else(|| settings.roll.and_then(|m| m.custom));
                settings.roll = Some(RollMatch { rgb, custom });
                settings.hints.base_rgb = None;
            } else {
                set_roll_base(&mut settings, rgb, &small);
            }
            (settings_json(&settings), warning)
        } else {
            let bytes = before
                .as_deref()
                .ok_or("The matched settings disappeared")?;
            let reset =
                reset_match(bytes).map_err(|e| format!("Could not reset saved settings: {e}"))?;
            (reset, None)
        };
        let frame = RollFrame {
            file: file.to_string(),
            before,
            after,
        };
        Ok((frame, warning))
    }

    /// Write prepared frames. Every settings file is backed up where it can't be read, and
    /// checked for changes, before the first is replaced. If a write fails, the frames already
    /// written get their settings back.
    pub(crate) fn apply_roll_base(
        &self,
        frames: &[RollFrame],
        before: Option<&[u8]>,
        settings: Option<&MatchSettings>,
    ) -> Result<(), String> {
        let _changing = lock(&self.sidecars);
        let unchanged = |file: &str, e: io::Error| format!("{file}: {e}. No changes made");
        for frame in frames {
            self.settings_for_update(&frame.file)
                .map_err(|e| unchanged(&frame.file, e))?;
        }
        self.backup_unknown_match(before)
            .map_err(|e| unchanged("Roll settings", e))?;
        // Checked last: another program doesn't wait for the lock, and backups take time.
        for frame in frames {
            let now = self.read_sidecar(&frame.file);
            if now.map_err(|e| unchanged(&frame.file, e))? != frame.before {
                return Err(format!(
                    "{}: settings changed during matching. No changes made",
                    frame.file
                ));
            }
        }
        if self
            .match_record()
            .map_err(|e| unchanged("Roll settings", e))?
            .as_deref()
            != before
        {
            return Err("Roll settings changed during matching. No changes made".to_string());
        }
        // Commit the record last: a failed replacement leaves the old one in place.
        let rollback = |i: usize, file: &str, e: io::Error| {
            let restored = |frame: &&RollFrame| self.restore_settings(frame).is_ok();
            let stuck = i - frames[..i].iter().filter(restored).count();
            match stuck {
                0 => unchanged(file, e),
                _ => format!("{file}: {e}. {stuck} of {} frames changed", frames.len()),
            }
        };
        for (i, frame) in frames.iter().enumerate() {
            self.write_sidecar(&frame.file, &frame.after)
                .map_err(|e| rollback(i, &frame.file, e))?;
        }
        self.write_match(settings)
            .map_err(|e| rollback(frames.len(), "Roll settings", e))
    }

    fn restore_settings(&self, frame: &RollFrame) -> io::Result<()> {
        let path = self.sidecar(&frame.file);
        match &frame.before {
            Some(bytes) => reversal_core::write_atomic(&path, bytes),
            None => std::fs::remove_file(path),
        }
    }

    /// Write a frame's DNG with its remembered settings, or the automatic ones if it has none.
    /// Returns the path, the size in bytes, and anything the user should know.
    pub fn export_frame(&self, file: &str) -> Result<(PathBuf, u64, Option<String>), String> {
        let listing = self.listing().map_err(|e| listing_error(e).1)?;
        let input = listing.resolve(file).map_err(|(_, message)| message)?;
        let out = listing.output_path(file);
        pipeline::replaceable(&out)?;
        let (scan, shot) =
            reversal_core::decode::decode_with_shot(&input).map_err(|e| e.to_string())?;
        let small = invert::analysis_image(&scan);
        let used = self
            .read_sidecar(file)
            .map_err(|e| format!("Could not access saved settings: {e}"))?;
        let (settings, warning) = settings_from(used.as_deref(), &small);
        std::fs::create_dir_all(&self.out_dir).map_err(|e| e.to_string())?;
        let lossless = Compression::LosslessJpeg;
        let bytes = pipeline::export(&input, scan, shot, &settings, lossless, &out)
            .map_err(|e| e.to_string())?;
        // What's in the DNG, not what's in the sidecar: that may have changed while this ran.
        reversal_core::write_atomic(&self.in_dng(file), &settings_json(&settings))
            .map_err(|e| e.to_string())?;
        Ok((out, bytes, warning.map(|w| w.message().to_string())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A folder with one frame, deleted when the test ends.
    struct TempFolder(Folder);

    impl TempFolder {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("reversal-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(dir.join("positives")).unwrap();
            std::fs::write(dir.join("a.NEF"), b"raw").unwrap();
            TempFolder(Folder::new(dir))
        }
    }

    impl Drop for TempFolder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0.dir);
        }
    }

    #[test]
    fn a_save_cut_short_leaves_its_frames_to_offer_again() {
        let temp = TempFolder::new("saving");
        let folder = &temp.0;
        std::fs::write(folder.dir.join("b.NEF"), b"raw").unwrap();
        assert!(folder.listing().unwrap().unfinished_save().is_empty());
        let files = [
            "a.NEF".to_string(),
            "b.NEF".to_string(),
            "gone.NEF".to_string(),
        ];
        folder.saving_starts(&files);
        // A frame that left the folder since isn't offered.
        assert_eq!(
            folder.listing().unwrap().unfinished_save(),
            ["a.NEF", "b.NEF"]
        );
        folder.saving_reached("a.NEF");
        assert_eq!(folder.listing().unwrap().unfinished_save(), ["b.NEF"]);
        // A new folder object reads what the last one left, as after the app was closed.
        assert_eq!(
            Folder::new(folder.dir.clone())
                .listing()
                .unwrap()
                .unfinished_save(),
            ["b.NEF"]
        );
        folder.saving_reached("b.NEF");
        folder.saving_reached("gone.NEF");
        assert!(!folder.out_dir.join(SAVING_LIST).exists());
        folder.saving_starts(&files);
        folder.saving_forgotten().unwrap();
        assert!(folder.listing().unwrap().unfinished_save().is_empty());
        folder.saving_forgotten().unwrap(); // Already gone.
        std::fs::create_dir(folder.out_dir.join(SAVING_LIST)).unwrap();
        assert!(folder.saving_forgotten().is_err());
    }

    #[test]
    fn frame_state_follows_settings_and_dng() {
        let temp = TempFolder::new("state");
        let folder = &temp.0;
        let state = folder.frame_state("a.NEF");
        assert!(!state.saved && !state.edited && !state.manual_setup);

        let mut settings = self::settings();
        settings.adjust.exposure = 20.0;
        folder.save_settings("a.NEF", &settings).unwrap();
        let state = folder.frame_state("a.NEF");
        assert!(!state.saved && state.edited && !state.manual_setup);

        std::fs::write(folder.output_path("a.NEF"), b"dng").unwrap();
        std::fs::write(folder.in_dng("a.NEF"), settings_json(&settings)).unwrap();
        let state = folder.frame_state("a.NEF");
        assert!(state.saved && !state.edited);

        settings.hints.base = Some(settings.estimate.base_area);
        folder.save_settings("a.NEF", &settings).unwrap();
        let state = folder.frame_state("a.NEF");
        assert!(state.saved && state.edited && state.manual_setup);

        // A chosen film type is set up by hand too.
        settings.hints.base = None;
        settings.hints.film = Some(invert::Film::Bw);
        folder.save_settings("a.NEF", &settings).unwrap();
        assert!(folder.frame_state("a.NEF").manual_setup);

        // Back to the detected type: no choice in the hints, but not what the DNG holds.
        settings.hints.film = None;
        std::fs::write(folder.in_dng("a.NEF"), settings_json(&settings)).unwrap();
        settings.estimate.film = invert::Film::Bw;
        folder.save_settings("a.NEF", &settings).unwrap();
        let state = folder.frame_state("a.NEF");
        assert!(state.edited && !state.manual_setup);

        // Saved without ever being opened, a frame has no settings of its own that could
        // differ from its DNG's, whatever film it was detected as.
        let mut detected = self::settings();
        detected.estimate.film = invert::Film::Bw;
        std::fs::write(folder.output_path("b.NEF"), b"dng").unwrap();
        std::fs::write(folder.in_dng("b.NEF"), settings_json(&detected)).unwrap();
        let state = folder.frame_state("b.NEF");
        assert!(state.saved && !state.edited && !state.manual_setup);

        // A DNG from before its settings were recorded says nothing about its film, so a
        // frame with automatic settings beside it isn't edited, whatever film those hold.
        std::fs::write(folder.dir.join("c.NEF"), b"raw").unwrap();
        folder.save_settings("c.NEF", &detected).unwrap();
        std::fs::write(folder.output_path("c.NEF"), b"dng").unwrap();
        let state = folder.frame_state("c.NEF");
        assert!(state.saved && !state.edited);
    }

    #[test]
    fn going_back_to_where_a_frame_was_clears_edited() {
        let temp = TempFolder::new("back");
        let folder = &temp.0;
        let auto = self::settings();
        let mut changed = auto.clone();
        changed.adjust.whites = -30.0;

        // Never saved: the automatic settings are where it started.
        folder.save_settings("a.NEF", &changed).unwrap();
        assert!(folder.frame_state("a.NEF").edited);
        folder.save_settings("a.NEF", &auto).unwrap();
        assert!(!folder.frame_state("a.NEF").edited);

        // Saved: the DNG's settings are, even when they aren't the automatic ones.
        folder.save_settings("a.NEF", &changed).unwrap();
        std::fs::write(folder.output_path("a.NEF"), b"dng").unwrap();
        std::fs::write(folder.in_dng("a.NEF"), settings_json(&changed)).unwrap();
        folder.save_settings("a.NEF", &auto).unwrap();
        assert!(folder.frame_state("a.NEF").edited);
        folder.save_settings("a.NEF", &changed).unwrap();
        assert!(!folder.frame_state("a.NEF").edited);
    }

    #[test]
    fn a_match_remembers_the_local_base_and_respects_later_choices() {
        let small = small_scan();
        let mut frame = settings();
        let rgb = [0.7, 0.6, 0.5];
        frame.hints.base = Some(NRect::FULL);
        frame.adjust.exposure = 15.0;
        set_roll_base(&mut frame, rgb, &small);
        assert_eq!(frame.hints.base, None);
        assert_eq!(frame.estimate.base_rgb, rgb);
        assert_eq!(local_base(&frame.hints, frame.roll), Some(NRect::FULL));
        set_roll_base(&mut frame, [0.6; 3], &small);
        let mut detect = frame.clone();
        detect.hints.base_rgb = None;
        let reset = |frame: &Settings| {
            let bytes = reset_match(&settings_json(frame)).unwrap();
            saved_settings(&bytes, &settings(), &small).0
        };
        let detect = reset(&detect);
        assert_eq!(detect.hints, Hints::default());
        assert_eq!(detect.roll, None);
        let frame = reset(&frame);
        assert_eq!(frame.hints.base, Some(NRect::FULL));
        assert_eq!(frame.hints.base_rgb, None);
        assert_eq!(frame.adjust.exposure, 15.0);
        assert_eq!(frame.roll, None);
    }

    #[test]
    fn older_matches_remain_available() {
        let small = small_scan();
        let mut old = settings();
        let rgb = [0.7, 0.6, 0.5];
        old.hints.base_rgb = Some(rgb);
        for base in [None, Some(NRect::FULL)] {
            old.hints.base = base;
            let (loaded, warning) = saved_settings(&settings_json(&old), &settings(), &small);
            assert_eq!(loaded.hints, old.hints);
            assert_eq!(loaded.roll, Some(RollMatch { rgb, custom: base }));
            assert!(warning.is_none());
        }
        // A model that measured differently keeps the match among the user's choices.
        old.model = MODEL_VERSION - 1;
        let (loaded, _) = saved_settings(&settings_json(&old), &settings(), &small);
        assert_eq!(loaded.roll.map(|roll| roll.rgb), Some(rgb));
    }

    #[test]
    fn only_a_complete_match_with_compatible_readings_opens_without_review() {
        use crate::pipeline::tests::{a_shot, scan_recording};
        let temp = TempFolder::new("roll-record");
        let folder = &temp.0;
        let path = folder.out_dir.join("roll.reversal.json");
        let files = ["a.dng", "b.dng"];
        let readings = files.map(|file| {
            scan_recording(&folder.dir.join(file), a_shot());
            folder.read_roll_base(file, None).unwrap()
        });
        let rgb = [0.3; 3];
        let matched = || {
            let frame = |name: &str| {
                (
                    name.to_string(),
                    MatchedBase {
                        rgb,
                        active: Some(rgb),
                    },
                )
            };
            Vec::from(files.map(frame))
        };
        let decision = || json!(folder.migration(matched()));
        assert_eq!(decision()["reason"], "legacy");
        let mut record = json!(MatchSettings::new(&readings, &[true, false], &[rgb; 2]));
        record["model"] = json!(MODEL_VERSION - 1);
        std::fs::write(&path, record.to_string()).unwrap();
        assert!(folder.migration(matched()).is_none());
        // Even the sole reference can leave. The other frame's value remains valid.
        let mut remaining = matched();
        remaining.remove(0);
        assert!(folder.migration(remaining).is_none());
        let mut inactive = matched();
        inactive[0].1.active = None;
        assert!(folder.migration(inactive).is_none());
        for active in [Some(rgb), None] {
            let mut changed = matched();
            changed[0].1.rgb = [0.5; 3];
            changed[0].1.active = active;
            assert!(folder.migration(changed).is_some());
        }
        let mut changed = matched();
        changed[0].1.active = Some([0.6; 3]);
        assert!(folder.migration(changed).is_some());
        let version = record["version"].clone();
        record["version"] = json!(0);
        std::fs::write(&path, record.to_string()).unwrap();
        assert_eq!(decision()["references"], json!(["a.dng"]));
        let mut subset = matched();
        subset.pop();
        assert_eq!(json!(folder.migration(subset))["reason"], "incomplete");
        record["version"] = version;
        assert!(folder.migration(Vec::new()).is_none());
        record["frames"]["a.dng"]["reference"] = json!(false);
        std::fs::write(&path, record.to_string()).unwrap();
        assert_eq!(decision()["reason"], "incomplete");
        std::fs::write(&path, b"broken").unwrap();
        assert_eq!(decision()["reason"], "incomplete");
        let (frame, _) = folder
            .prepare_roll_frame("a.dng", Some([0.3; 3]), false)
            .unwrap();
        let frames = [frame];
        assert!(folder.apply_roll_base(&frames, None, None).is_err());
        assert!(folder.read_sidecar("a.dng").unwrap().is_none());
        assert_eq!(std::fs::read(&path).unwrap(), b"broken");
        let settings = MatchSettings::new(&readings, &[true, false], &[rgb; 2]);
        folder
            .apply_roll_base(&frames, Some(b"broken"), Some(&settings))
            .unwrap();
        assert_eq!(
            std::fs::read(path.with_extension("json.bak")).unwrap(),
            b"broken"
        );
    }

    #[test]
    fn updating_a_match_keeps_a_new_custom_sample_active() {
        use crate::pipeline::tests::{a_shot, scan_recording};
        let temp = TempFolder::new("roll-custom");
        let folder = &temp.0;
        scan_recording(&folder.dir.join("a.dng"), a_shot());
        let mut old = settings();
        old.model = MODEL_VERSION - 1;
        old.hints.base = Some(NRect::centered(0.3));
        old.roll = Some(RollMatch {
            rgb: [0.7; 3],
            custom: None,
        });
        folder.save_settings("a.dng", &old).unwrap();
        let rgb = [0.4; 3];
        let (updated, _) = folder.prepare_roll_frame("a.dng", Some(rgb), true).unwrap();
        let updated: Settings = serde_json::from_slice(&updated.after).unwrap();
        assert_eq!(updated.hints, old.hints);
        assert_eq!(
            updated.roll,
            Some(RollMatch {
                rgb,
                custom: old.hints.base
            })
        );
    }

    #[test]
    fn matching_backs_up_settings_it_cannot_read_and_says_so() {
        use crate::pipeline::tests::{a_shot, scan_recording};
        let temp = TempFolder::new("roll-invalid");
        let folder = &temp.0;
        let file = "s.dng";
        scan_recording(&folder.dir.join(file), a_shot());
        let path = folder.sidecar(file);
        std::fs::write(&path, b"broken").unwrap();
        let (frame, warning) = folder
            .prepare_roll_frame(file, Some([0.2; 3]), false)
            .unwrap();
        assert_eq!(warning, Some(SettingsWarning::Invalid));
        assert_eq!(std::fs::read(&path).unwrap(), b"broken");
        folder.apply_roll_base(&[frame], None, None).unwrap();
        let backup = path.with_extension("json.bak");
        assert_eq!(std::fs::read(backup).unwrap(), b"broken");
        assert!(folder.frame_state(file).matched.is_some());
        let (frame, warning) = folder.prepare_roll_frame(file, None, false).unwrap();
        assert_eq!(warning, None);
        folder.apply_roll_base(&[frame], None, None).unwrap();
        assert!(folder.frame_state(file).matched.is_none());
        assert!(!folder.frame_state(file).edited);
    }

    #[test]
    fn a_concurrent_edit_prevents_writing_any_part_of_a_match() {
        let temp = TempFolder::new("roll-concurrent");
        let folder = &temp.0;
        std::fs::write(folder.dir.join("b.NEF"), b"raw").unwrap();
        let frames = ["a.NEF", "b.NEF"].map(|file| RollFrame {
            file: file.into(),
            before: None,
            after: settings_json(&settings()),
        });
        let mut changed = settings();
        changed.adjust.exposure = 10.0;
        folder.save_settings("b.NEF", &changed).unwrap();
        assert!(folder.apply_roll_base(&frames, None, None).is_err());
        assert!(!folder.sidecar("a.NEF").exists());
        assert_eq!(
            std::fs::read(folder.sidecar("b.NEF")).unwrap(),
            settings_json(&changed)
        );
    }

    #[test]
    fn a_match_that_fails_while_writing_restores_the_frames_already_written() {
        let temp = TempFolder::new("roll-partial");
        let folder = &temp.0;
        // The settings file's name just fits, and the temporary file written first doesn't.
        let long = format!("{}.NEF", "c".repeat(236));
        for file in ["b.NEF", &long] {
            std::fs::write(folder.dir.join(file), b"raw").unwrap();
        }
        let mut edited = settings();
        edited.adjust.exposure = 10.0;
        folder.save_settings("a.NEF", &edited).unwrap();
        let before = std::fs::read(folder.sidecar("a.NEF")).unwrap();
        let frames = ["a.NEF", "b.NEF", &long].map(|file| RollFrame {
            file: file.into(),
            before: folder.read_sidecar(file).unwrap(),
            after: settings_json(&settings()),
        });
        let error = folder.apply_roll_base(&frames, None, None).unwrap_err();
        assert!(error.starts_with(&long) && error.ends_with(". No changes made"));
        assert_eq!(std::fs::read(folder.sidecar("a.NEF")).unwrap(), before);
        assert!(!folder.sidecar("b.NEF").exists());
    }

    #[test]
    fn dropping_an_unused_older_match_is_no_edit() {
        let temp = TempFolder::new("roll-unused");
        let folder = &temp.0;
        let mut frame = settings();
        frame.hints.base = Some(NRect::FULL);
        frame.hints.base_rgb = Some([0.2; 3]);
        std::fs::write(folder.output_path("a.NEF"), b"dng").unwrap();
        std::fs::write(folder.in_dng("a.NEF"), settings_json(&frame)).unwrap();
        // Reset leaves only the sample, as switching to Roll and back to Custom does.
        frame = saved_settings(
            &reset_match(&settings_json(&frame)).unwrap(),
            &settings(),
            &small_scan(),
        )
        .0;
        folder.save_settings("a.NEF", &frame).unwrap();
        let state = folder.frame_state("a.NEF");
        assert!(state.saved && !state.edited && state.matched.is_none());
        frame.hints.base = None;
        folder.save_settings("a.NEF", &frame).unwrap();
        assert!(folder.frame_state("a.NEF").edited);
    }

    #[test]
    fn a_picked_or_detected_base_is_clear_film_to_a_roll() {
        let reading = |source| RollReading {
            file: "a.NEF".to_string(),
            base_rgb: [0.3, 0.4, 0.25],
            source,
            sample: Sample::default(),
            picture: None,
            capture: invert::Capture::default(),
        };
        assert!(reading(BaseSource::Picked).frame_base().found);
        assert!(reading(BaseSource::Detected).frame_base().found);
        assert!(!reading(BaseSource::Unsure).frame_base().found);
    }

    #[cfg(unix)]
    #[test]
    fn a_listing_does_not_guess_output_names_from_a_partial_read() {
        use std::os::unix::fs::symlink;
        let temp = TempFolder::new("partial-list");
        let folder = &temp.0;
        symlink("gone.NEF", folder.dir.join("gone.dng")).unwrap();
        assert_eq!(folder.listing().unwrap().files(), ["a.NEF"]);
        // A loop makes metadata fail even when the tests run as root.
        symlink("a.dng", folder.dir.join("a.dng")).unwrap();
        let listing = folder.listing().unwrap();
        assert_eq!(listing.files(), ["a.NEF"]);
        assert!(listing.output_path("a.NEF").ends_with("a.NEF-positive.dng"));
        assert!(listing.resolve("a.dng").is_err());
        std::fs::remove_file(folder.dir.join("a.NEF")).unwrap();
        assert!(folder.listing().is_err());
    }

    #[test]
    fn a_listing_answers_for_every_frame_from_one_reading_of_the_folder() {
        let temp = TempFolder::new("listing");
        let folder = &temp.0;
        for name in ["b.NEF", "B.dng", "c.RAF", "notes.txt", "c-positive.dng"] {
            std::fs::write(folder.dir.join(name), b"raw").unwrap();
        }
        let listing = folder.listing().unwrap();
        // Scans only, sorted, without the positive that sits among them.
        assert_eq!(listing.files(), ["B.dng", "a.NEF", "b.NEF", "c.RAF"]);
        for file in listing.files() {
            assert_eq!(listing.resolve(file), folder.resolve(file));
            assert_eq!(listing.output_path(file), folder.output_path(file));
        }
        // Scans that share a stem, whatever its case, keep their whole names apart.
        let out = |name: &str| listing.output_path(name).file_name().unwrap().to_owned();
        assert_eq!(out("a.NEF"), "a-positive.dng");
        assert_eq!(out("b.NEF"), "b.NEF-positive.dng");
        assert_eq!(out("B.dng"), "B.dng-positive.dng");
        // Only what's listed resolves: no other file, and no way out of the folder.
        for name in ["notes.txt", "c-positive.dng", "../a.NEF", "missing.NEF", ""] {
            assert!(listing.resolve(name).is_err(), "{name}");
        }
        // A listing is the folder as it was: a scan added since isn't in it.
        std::fs::write(folder.dir.join("d.NEF"), b"raw").unwrap();
        assert!(listing.resolve("d.NEF").is_err());
        assert!(folder.resolve("d.NEF").is_ok());
    }

    #[test]
    fn a_listing_tells_each_frames_state_as_the_folder_does() {
        let temp = TempFolder::new("listing-state");
        let folder = &temp.0;
        std::fs::write(folder.dir.join("b.NEF"), b"raw").unwrap();
        let mut edited = self::settings();
        edited.adjust.exposure = 10.0;
        folder.save_settings("b.NEF", &edited).unwrap();
        std::fs::write(folder.output_path("a.NEF"), b"dng").unwrap();
        let listing = folder.listing().unwrap();
        let state = |file: &str| {
            let s = listing.frame_state(file);
            (s.saved, s.edited, s.manual_setup)
        };
        assert_eq!(state("a.NEF"), (true, false, false));
        assert_eq!(state("b.NEF"), (false, true, false));
    }

    #[test]
    fn saving_adjustments_replaces_an_old_models_measurements() {
        let temp = TempFolder::new("old-adjustments");
        let folder = &temp.0;
        let mut old = settings();
        old.model = MODEL_VERSION - 1;
        old.estimate.base_rgb = [0.2; 3];
        folder.save_settings("a.NEF", &old).unwrap();
        let mut edited = settings();
        edited.adjust.exposure = 15.0;
        folder.save_adjustments("a.NEF", &edited).unwrap();
        let bytes = folder.read_sidecar("a.NEF").unwrap().unwrap();
        assert_eq!(serde_json::from_slice::<Settings>(&bytes).unwrap(), edited);
    }

    #[test]
    fn saving_adjustments_keeps_what_a_roll_measured() {
        let temp = TempFolder::new("adjustments");
        let folder = &temp.0;
        let before_roll = self::settings();
        let mut rolled = before_roll.clone();
        rolled.hints.base_rgb = Some([0.3, 0.4, 0.25]);
        rolled.estimate.base_rgb = [0.3, 0.4, 0.25];
        folder.save_settings("a.NEF", &rolled).unwrap();

        let mut edited = before_roll;
        edited.adjust.exposure = 42.0;
        folder.save_adjustments("a.NEF", &edited).unwrap();

        let bytes = std::fs::read(folder.sidecar("a.NEF")).unwrap();
        let saved: Settings = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(saved.adjust.exposure, 42.0);
        assert_eq!(saved.hints, rolled.hints);
        assert_eq!(saved.estimate.base_rgb, rolled.estimate.base_rgb);
    }

    #[test]
    fn a_late_adjustment_after_reset_keeps_the_local_base_and_detected_film() {
        let temp = TempFolder::new("deferred-reset");
        let folder = &temp.0;
        let mut frame = settings();
        frame.estimate.film = Film::Bw;
        let rgb = [0.7; 3];
        frame.roll = Some(RollMatch {
            rgb,
            custom: Some(NRect::FULL),
        });
        frame.hints.base_rgb = Some(rgb);
        folder.save_settings("a.NEF", &frame).unwrap();
        let (reset, _) = folder.prepare_roll_frame("a.NEF", None, false).unwrap();
        folder.apply_roll_base(&[reset], None, None).unwrap();
        frame.adjust.exposure = 33.0;
        folder.save_adjustments("a.NEF", &frame).unwrap();
        let bytes = folder.read_sidecar("a.NEF").unwrap().unwrap();
        let (saved, _) = saved_settings(&bytes, &settings(), &small_scan());
        assert_eq!(saved.roll, None);
        assert_eq!(saved.hints.base_rgb, None);
        assert_eq!(saved.hints.base, Some(NRect::FULL));
        assert_eq!(saved.adjust.exposure, 33.0);
        assert_eq!(saved.estimate.film, Film::Bw);
        assert_eq!(saved.hints.film, None);
    }

    #[test]
    fn after_reset_only_a_changed_adjustment_clears_the_old_develop_warning() {
        let temp = TempFolder::new("deferred-old");
        let folder = &temp.0;
        let mut old = settings();
        old.model = MODEL_VERSION - 1;
        old.hints.base_rgb = Some([0.6; 3]);
        old.adjust.exposure = 12.0;
        folder.save_settings("a.NEF", &old).unwrap();
        let (reset, _) = folder.prepare_roll_frame("a.NEF", None, false).unwrap();
        folder.apply_roll_base(&[reset], None, None).unwrap();

        let read = || folder.read_sidecar("a.NEF").unwrap().unwrap();
        let loaded = || saved_settings(&read(), &settings(), &small_scan());
        let (mut current, warning) = loaded();
        assert_eq!(warning, Some(SettingsWarning::Older));
        folder.save_adjustments("a.NEF", &current).unwrap();
        assert_eq!(loaded().1, Some(SettingsWarning::Older));
        current.adjust.exposure = 33.0;
        folder.save_adjustments("a.NEF", &current).unwrap();
        let (edited, warning) = loaded();
        assert_eq!(warning, None);
        assert_eq!(edited.adjust.exposure, 33.0);
        let saved: serde_json::Value = serde_json::from_slice(&read()).unwrap();
        assert_eq!(saved["model"], old.model);
        assert_eq!(saved["develop_model"], MODEL_VERSION);
        assert!(saved["estimate"].is_null() && saved["roll"].is_null());
    }

    #[test]
    fn a_kept_custom_crop_survives_saving_and_never_marks_a_frame_edited() {
        let temp = TempFolder::new("kept-crop");
        let folder = &temp.0;
        let area = NRect {
            x0: 0.1,
            y0: 0.2,
            x1: 0.6,
            y1: 0.7,
        };
        let mut kept = self::settings();
        kept.custom_crop = Some(area);
        folder.save_settings("a.NEF", &kept).unwrap();
        assert!(!folder.frame_state("a.NEF").edited);

        let mut next = self::settings();
        next.custom_crop = Some(area);
        folder.save_adjustments("a.NEF", &next).unwrap();
        let bytes = std::fs::read(folder.sidecar("a.NEF")).unwrap();
        let saved: Settings = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(saved.custom_crop, Some(area));

        // An older model's sidecar is measured again, and the kept crop stays.
        let mut old = serde_json::to_value(&kept).unwrap();
        old["model"] = serde_json::json!(0);
        let (auto, small) = (self::settings(), small_scan());
        let (remeasured, _) = saved_settings(&serde_json::to_vec(&old).unwrap(), &auto, &small);
        assert_eq!(remeasured.custom_crop, Some(area));
    }

    #[test]
    fn saving_adjustments_of_a_frame_without_a_sidecar_writes_them_all() {
        let temp = TempFolder::new("first-adjustments");
        let folder = &temp.0;
        let mut edited = self::settings();
        edited.adjust.exposure = 42.0;
        folder.save_adjustments("a.NEF", &edited).unwrap();
        let bytes = std::fs::read(folder.sidecar("a.NEF")).unwrap();
        let saved: Settings = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(saved, edited);
    }

    #[test]
    fn a_saved_frame_carries_what_its_scan_records_about_the_shot() {
        use crate::pipeline::tests::{a_shot, scan_recording};
        let temp = TempFolder::new("save-shot");
        let folder = &temp.0;
        scan_recording(&folder.dir.join("s.dng"), a_shot());
        let (out, _, warning) = folder.export_frame("s.dng").unwrap();
        assert_eq!(warning, None);
        assert_eq!(reversal_core::decode::shot(&out).unwrap(), a_shot());
    }

    #[test]
    fn copied_adjustments_leave_the_rest_of_a_frame_as_it_is() {
        let temp = TempFolder::new("copy");
        let folder = &temp.0;
        let (auto, small) = (settings(), small_scan());
        let mut from = Adjust {
            exposure: 30.0,
            temperature: 12.0,
            straighten: 2.0,
            ..Adjust::default()
        };

        // A frame with settings of its own keeps its measurements, choices and geometry.
        let area = NRect {
            x0: 0.1,
            y0: 0.2,
            x1: 0.6,
            y1: 0.7,
        };
        let mut own = auto.clone();
        own.hints.base = Some(area);
        own.custom_crop = Some(area);
        own.adjust.contrast = -15.0;
        own.adjust.rotate = 1;
        folder.save_settings("a.NEF", &own).unwrap();
        // One that was never opened has none.
        std::fs::write(folder.dir.join("b.NEF"), b"raw").unwrap();
        let files = ["a.NEF".to_string(), "b.NEF".to_string()];
        folder.copy_develop(&from, true, &files).unwrap();

        let sidecar = std::fs::read(folder.sidecar("a.NEF")).unwrap();
        let (now, warning) = saved_settings(&sidecar, &auto, &small);
        let mut expected = own.clone();
        expected.adjust = own.adjust.with_develop_of(&from, true);
        assert_eq!((now, warning), (expected, None));
        assert!(folder.frame_state("a.NEF").edited);

        // It gets a sidecar with the adjustments alone, and is measured when it's read, with
        // nothing to warn of.
        let sidecar = std::fs::read(folder.sidecar("b.NEF")).unwrap();
        let (now, warning) = saved_settings(&sidecar, &auto, &small);
        let mut expected = auto.clone();
        expected.adjust = Adjust::default().with_develop_of(&from, true);
        assert_eq!((now, warning), (expected, None));
        assert!(folder.frame_state("b.NEF").edited);

        // From black and white film, only the tone goes over.
        from.exposure = -5.0;
        folder.copy_develop(&from, false, &files[1..]).unwrap();
        let sidecar = std::fs::read(folder.sidecar("b.NEF")).unwrap();
        let (now, _) = saved_settings(&sidecar, &auto, &small);
        assert_eq!((now.adjust.exposure, now.adjust.temperature), (-5.0, 12.0));

        // Copy leaves the old measurements for opening to replace. Only a
        // change to Develop clears the reminder, and only for this model.
        let old =
            json!({ "model": 1, "estimate": { "log_range": 3 }, "adjust": { "whites": 9.0 } });
        let same = Adjust {
            whites: 9.0,
            ..Adjust::default()
        };
        let unchanged = develop_copied(Some(old.to_string().as_bytes()), &same, true).unwrap();
        assert_eq!(
            saved_settings(&unchanged, &auto, &small).1,
            Some(SettingsWarning::Older)
        );
        std::fs::write(folder.sidecar("b.NEF"), old.to_string()).unwrap();
        folder.copy_develop(&from, true, &files[1..]).unwrap();
        let sidecar = std::fs::read(folder.sidecar("b.NEF")).unwrap();
        let mut kept: serde_json::Value = serde_json::from_slice(&sidecar).unwrap();
        assert_eq!(kept["estimate"], old["estimate"]);
        assert_eq!(kept["model"], old["model"]);
        let (now, warning) = saved_settings(&sidecar, &auto, &small);
        assert_eq!(now.adjust.exposure, -5.0);
        assert_eq!(now.model, MODEL_VERSION);
        assert_eq!(warning, None);
        kept["develop_model"] = json!(MODEL_VERSION - 1);
        assert_eq!(
            saved_settings(kept.to_string().as_bytes(), &auto, &small).1,
            Some(SettingsWarning::Older)
        );

        // Replacing invalid settings preserves the original, including non-JSON data.
        std::fs::write(folder.sidecar("b.NEF"), b"not json").unwrap();
        folder.copy_develop(&from, true, &files[1..]).unwrap();
        let backup = folder.sidecar("b.NEF").with_extension("json.bak");
        assert_eq!(std::fs::read(&backup).unwrap(), b"not json");
        let sidecar = std::fs::read(folder.sidecar("b.NEF")).unwrap();
        let (now, warning) = saved_settings(&sidecar, &auto, &small);
        assert_eq!((now.adjust.exposure, warning), (-5.0, None));
        // So is one that is JSON, but not a frame's choices: its frame opens with defaults.
        let odd = json!({ "model": 7, "estimate": "broken", "adjust": { "rotate": 1 } });
        std::fs::write(folder.sidecar("b.NEF"), odd.to_string()).unwrap();
        folder.copy_develop(&from, true, &files[1..]).unwrap();
        assert_eq!(std::fs::read(&backup).unwrap(), b"not json");
        assert_eq!(
            std::fs::read_to_string(backup.with_extension("bak.1")).unwrap(),
            odd.to_string()
        );
        let sidecar = std::fs::read(folder.sidecar("b.NEF")).unwrap();
        let (now, warning) = saved_settings(&sidecar, &auto, &small);
        assert_eq!((now.adjust.exposure, warning), (-5.0, None));
    }

    #[test]
    fn copied_adjustments_change_only_what_differs_in_a_sidecar() {
        let temp = TempFolder::new("copy-keys");
        let folder = &temp.0;
        let from = Adjust {
            exposure: 30.0,
            straighten: 2.0,
            ..Adjust::default()
        };
        // What a later version might add, here and inside the adjustments, and a value
        // written as its text has it.
        let stored = r#"{ "model": 7, "later": [1, 2], "adjust": { "contrast": 0.1, "rotate": 3, "vignette": 12.0 } }"#;
        std::fs::create_dir_all(&folder.out_dir).unwrap();
        std::fs::write(folder.sidecar("a.NEF"), stored).unwrap();
        // Named twice, a frame is one.
        let files = ["a.NEF".to_string(), "a.NEF".to_string()];
        assert_eq!(folder.copy_develop(&from, true, &files), Ok(1));
        let text = std::fs::read_to_string(folder.sidecar("a.NEF")).unwrap();
        let now: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(now["later"], json!([1, 2]));
        assert_eq!(now["adjust"]["vignette"], json!(12.0));
        assert_eq!(now["adjust"]["rotate"], json!(3));
        assert_eq!(now["adjust"]["exposure"], json!(30.0));
        // The source's contrast is 0, so the frame's own goes; its geometry stays out of it.
        assert_eq!(now["adjust"]["contrast"], json!(0.0));
        assert_eq!(now["adjust"].get("straighten"), None);
        // An adjustment that didn't change keeps its text.
        std::fs::write(folder.sidecar("a.NEF"), stored).unwrap();
        let same_contrast = Adjust {
            contrast: 0.1,
            ..from.clone()
        };
        folder.copy_develop(&same_contrast, true, &files).unwrap();
        let text = std::fs::read_to_string(folder.sidecar("a.NEF")).unwrap();
        assert!(text.contains("\"contrast\": 0.1,"), "{text}");
    }

    #[test]
    fn a_copy_that_cant_read_a_sidecar_changes_no_frame() {
        let temp = TempFolder::new("copy-unread");
        let folder = &temp.0;
        let from = Adjust {
            exposure: 30.0,
            ..Adjust::default()
        };
        assert_eq!(folder.copy_develop(&from, true, &[]), Ok(0));
        // A sidecar that's there but can't be read, here because it's a folder: its frame
        // has choices that mustn't be taken for none. The error names it.
        std::fs::create_dir_all(folder.sidecar("b.NEF")).unwrap();
        let files = ["a.NEF", "b.NEF", "c.NEF"].map(String::from);
        let failed = folder.copy_develop(&from, true, &files).unwrap_err();
        assert_eq!(failed.file.as_deref(), Some("b.NEF"));
        assert_eq!(failed.copied, 0);
        assert!(!failed.message.is_empty());
        assert!(!folder.sidecar("a.NEF").exists() && !folder.sidecar("c.NEF").exists());
    }

    fn small_scan() -> Rgb32 {
        Rgb32 {
            width: 2,
            height: 2,
            data: vec![0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 0.1, 0.2, 0.3, 0.8, 0.7, 0.6],
        }
    }

    fn settings() -> Settings {
        Settings::new(
            invert::estimate_on(&small_scan(), &Hints::default()),
            Adjust::default(),
        )
    }

    #[test]
    fn backup_uses_the_same_validation_as_opening_the_frame() {
        let temp = TempFolder::new("invalid-settings");
        let folder = &temp.0;
        let path = folder.sidecar("a.NEF");
        let backup = path.with_extension("json.bak");
        let incomplete = json!({ "model": MODEL_VERSION, "estimate": {} }).to_string();
        std::fs::write(&path, &incomplete).unwrap();
        let (defaults, warning) = saved_settings(incomplete.as_bytes(), &settings(), &small_scan());
        assert_eq!(warning, Some(SettingsWarning::Invalid));
        assert!(!backup.exists());
        folder.settings_for_update("a.NEF").unwrap();
        folder.save_settings("a.NEF", &defaults).unwrap();
        assert_eq!(std::fs::read_to_string(&backup).unwrap(), incomplete);
        folder.save_settings("a.NEF", &defaults).unwrap();
        assert!(!backup.with_extension("bak.1").exists());

        // Older estimates and choices without measurements are still usable.
        for valid in [r#"{"model":1,"estimate":{}}"#, r#"{"adjust":{}}"#] {
            std::fs::write(&path, valid).unwrap();
            folder.save_settings("a.NEF", &defaults).unwrap();
            assert!(!backup.with_extension("bak.1").exists());
        }
    }

    #[test]
    fn roll_updates_and_adjustments_also_back_up_invalid_settings() {
        let temp = TempFolder::new("roll-backup");
        let folder = &temp.0;
        let path = folder.sidecar("a.NEF");
        std::fs::write(&path, b"[]").unwrap();
        folder.save_adjustments("a.NEF", &settings()).unwrap();
        assert_eq!(
            std::fs::read(path.with_extension("json.bak")).unwrap(),
            b"[]"
        );

        std::fs::write(&path, b"broken").unwrap();
        let mut matched = settings();
        matched.hints.base_rgb = Some([0.2; 3]);
        let frame = RollFrame {
            file: "a.NEF".to_string(),
            before: Some(b"broken".to_vec()),
            after: settings_json(&matched),
        };
        folder.apply_roll_base(&[frame], None, None).unwrap();
        assert_eq!(
            std::fs::read(path.with_extension("json.bak.1")).unwrap(),
            b"broken"
        );
        let updated: Settings = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        assert_eq!(updated.hints.base_rgb, Some([0.2; 3]));
    }

    #[test]
    fn inaccessible_settings_block_changes_and_export_until_access_returns() {
        use crate::pipeline::tests::{a_shot, scan_recording};
        let temp = TempFolder::new("inaccessible-settings");
        let folder = &temp.0;
        let file = "s.dng";
        scan_recording(&folder.dir.join(file), a_shot());
        let path = folder.sidecar(file);
        std::fs::create_dir(&path).unwrap();
        assert!(folder.save_settings(file, &settings()).is_err());
        assert!(folder.save_adjustments(file, &settings()).is_err());
        assert!(folder.read_roll_base(file, None).is_err());
        assert!(folder
            .prepare_roll_frame(file, Some([0.2; 3]), false)
            .is_err());
        let frame = RollFrame {
            file: file.to_string(),
            before: None,
            after: settings_json(&settings()),
        };
        assert!(folder.apply_roll_base(&[frame], None, None).is_err());
        assert!(folder.export_frame(file).unwrap_err().contains("settings"));
        assert!(!folder.output_path(file).exists());
        std::fs::remove_dir(&path).unwrap();
        folder.save_settings(file, &settings()).unwrap();
        assert!(folder.export_frame(file).is_ok());
    }

    #[test]
    fn saved_settings_warn_instead_of_failing_silently() {
        let (auto, small) = (settings(), small_scan());
        let mut mine = auto.clone();
        mine.adjust.exposure = 20.0;

        let (s, warning) = saved_settings(&serde_json::to_vec(&mine).unwrap(), &auto, &small);
        assert_eq!((s, warning), (mine.clone(), None));

        let (s, warning) = saved_settings(b"not json", &auto, &small);
        assert_eq!(s, auto);
        assert!(warning.is_some());
    }

    #[test]
    fn older_settings_keep_the_users_choices_and_are_measured_again() {
        let (auto, small) = (settings(), small_scan());
        let mut old_sidecar = json!({
            "model": 1,
            "estimate": { "d_lo": [0, 0, 0], "log_range": 3 },
            "hints": { "analysis": { "x0": 0.0, "y0": 0.0, "x1": 1.0, "y1": 0.5 } },
            "adjust": { "exposure": 20.0 },
        });
        let (s, warning) =
            saved_settings(&serde_json::to_vec(&old_sidecar).unwrap(), &auto, &small);
        assert_eq!(s.model, MODEL_VERSION);
        assert_eq!(s.adjust.exposure, 20.0);
        assert_eq!(s.hints.analysis, Some(s.estimate.area));
        assert_eq!(warning, Some(SettingsWarning::Older));
        old_sidecar["model"] = json!(MODEL_VERSION + 1);
        assert_eq!(
            saved_settings(old_sidecar.to_string().as_bytes(), &auto, &small).1,
            Some(SettingsWarning::Newer)
        );
    }
}

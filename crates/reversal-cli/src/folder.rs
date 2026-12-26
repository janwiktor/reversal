// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0. If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A folder of scans: which frames it holds, where their results and settings go.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use reversal_core::dng::Compression;
use reversal_core::image::{NRect, Rgb32};
use reversal_core::invert::{self, Adjust, Film, Hints, Settings, MODEL_VERSION};
use serde::{Deserialize, Serialize};

use crate::batch::lock;
use crate::pipeline;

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
    /// Held while changing the list of frames still to save.
    saving: Mutex<()>,
}

/// The frames of a save that are still to be written, kept next to the DNGs while it runs. A
/// save that was cut short, by the app being closed or the device needing a rest, leaves it
/// behind, and the page offers to finish.
const SAVING_LIST: &str = ".reversal-saving.json";

/// A frame's analysis image and the share of the roll's film base it's to get, read before
/// anything is written.
pub struct RollFrame {
    file: String,
    small: Rgb32,
    base_rgb: [f32; 3],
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
}

/// The parts of a sidecar that are the user's, readable from any model version.
#[derive(serde::Deserialize, Default)]
struct SavedChoices {
    #[serde(default)]
    model: u32,
    #[serde(default)]
    hints: Hints,
    #[serde(default)]
    adjust: Adjust,
    #[serde(default)]
    custom_crop: Option<NRect>,
    /// None in a frame that has no sidecar, and so nothing measured yet.
    #[serde(default)]
    estimate: Option<SavedEstimate>,
}

/// A sidecar's text with its adjustments given the tone of `from`, and its color too if
/// `color`. It's changed as JSON, and only in the adjustments that differ: whatever else it
/// holds stays, also what another version of the model put there. A sidecar that can't be
/// read as a frame's choices is replaced, as it is when its frame is next opened and changed.
fn develop_copied(
    stored: Option<&[u8]>,
    from: &Adjust,
    color: bool,
) -> serde_json::Result<Vec<u8>> {
    use serde_json::Value;
    let readable = stored
        .filter(|bytes| serde_json::from_slice::<SavedChoices>(bytes).is_ok())
        .and_then(|bytes| serde_json::from_slice::<Value>(bytes).ok());
    let mut saved = readable.unwrap_or_else(|| serde_json::json!({ "model": MODEL_VERSION }));
    let own: Adjust = saved
        .get("adjust")
        .and_then(|adjust| serde_json::from_value(adjust.clone()).ok())
        .unwrap_or_default();
    let before = serde_json::to_value(&own)?;
    let after = serde_json::to_value(own.with_develop_of(from, color))?;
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

/// Settings from a sidecar, for a frame with analysis image `small` and automatic settings
/// `auto`. Anything the user should know about the result comes back as a warning.
pub fn saved_settings(
    sidecar: &[u8],
    auto: &Settings,
    small: &Rgb32,
) -> (Settings, Option<String>) {
    let unreadable = || {
        let warning = "Could not read saved settings on this frame. Using defaults";
        (auto.clone(), Some(warning.to_string()))
    };
    let choices: SavedChoices = match serde_json::from_slice(sidecar) {
        Ok(c) => c,
        Err(_) => return unreadable(),
    };
    let measured = choices.estimate.is_some();
    if measured && choices.model == MODEL_VERSION {
        return match serde_json::from_slice(sidecar) {
            Ok(saved) => (saved, None),
            Err(_) => unreadable(),
        };
    }
    // An older model's measurements mean nothing now, and a sidecar that holds only choices,
    // as [`Folder::copy_develop`] writes for a frame that was never opened, has none: measure,
    // and keep the user's choices.
    let straight = small.straighten(choices.adjust.straighten);
    let mut settings = Settings::new(
        invert::estimate_on(&straight, &choices.hints),
        choices.adjust,
    );
    settings.hints = choices.hints;
    settings.custom_crop = choices.custom_crop;
    // Only measurements that were there and are now replaced are worth a word.
    let warning = "These settings are from an older version, so colors were measured again. \
                   Check your adjustments";
    (settings, measured.then(|| warning.to_string()))
}

/// A frame's settings: from its sidecar, or the automatic ones if it has none.
fn settings_from(sidecar: Option<&[u8]>, small: &Rgb32) -> (Settings, Option<String>) {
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
        let choices = |path: &Path| -> SavedChoices {
            std::fs::read(path)
                .ok()
                .and_then(|bytes| serde_json::from_slice(&bytes).ok())
                .unwrap_or_default()
        };
        let saved = self.output_path(file).is_file();
        let now = choices(&self.folder.sidecar(file));
        let before = if saved {
            choices(&self.folder.in_dng(file))
        } else {
            SavedChoices::default()
        };
        // A frame saved without ever being opened has no sidecar: it converts as whatever
        // it's detected as, which is what its DNG holds. And a DNG from before the record of
        // its settings was kept has no film to compare with. Neither is a change.
        let film = |choices: &SavedChoices| choices.estimate.as_ref().map(|e| e.film);
        let another_film = saved
            && matches!((film(&now), film(&before)), (Some(now), Some(before)) if now != before);
        FrameState {
            saved,
            edited: now.hints != before.hints || now.adjust != before.adjust || another_film,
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

impl Folder {
    pub fn new(dir: PathBuf) -> Self {
        Folder {
            out_dir: dir.join("positives"),
            dir,
            sidecars: Mutex::new(()),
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

    /// The folder's scans, sorted by name.
    fn raw_files(&self) -> Vec<String> {
        let mut files: Vec<String> = std::fs::read_dir(&self.dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.path().is_file())
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|n| is_scan_name(n))
            .collect();
        files.sort();
        files
    }

    /// The folder's scans, read once. Everything about which frames there are and where their
    /// DNGs go is answered from it, so a request about many frames reads the folder once and
    /// not once or twice for each of them.
    pub fn listing(&self) -> Listing<'_> {
        let files = self.raw_files();
        let mut sharing_stem = HashMap::new();
        for file in &files {
            *sharing_stem.entry(lowercase_stem(file)).or_insert(0) += 1;
        }
        Listing {
            folder: self,
            files,
            sharing_stem,
        }
    }

    /// Only names listed in the folder are accepted (no path traversal).
    pub fn resolve(&self, file: &str) -> Result<PathBuf, (u16, String)> {
        self.listing().resolve(file)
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

    /// The usual `<stem>-positive.dng`, or the full file name if another scan shares the stem.
    pub fn output_path(&self, file: &str) -> PathBuf {
        self.listing().output_path(file)
    }

    /// The settings a frame's DNG was written with.
    fn in_dng(&self, file: &str) -> PathBuf {
        self.sidecar(file).with_extension("in-dng.json")
    }

    pub fn frame_state(&self, file: &str) -> FrameState {
        self.listing().frame_state(file)
    }

    pub fn save_settings(&self, file: &str, settings: &Settings) -> std::io::Result<()> {
        let _changing = lock(&self.sidecars);
        self.write_settings(file, settings)
    }

    /// Keep a frame's adjustments and whatever is measured on disk: the page's measurements
    /// may be older, when a roll is rewriting them.
    pub fn save_adjustments(&self, file: &str, settings: &Settings) -> std::io::Result<()> {
        let _changing = lock(&self.sidecars);
        let on_disk = std::fs::read(self.sidecar(file))
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Settings>(&bytes).ok());
        match on_disk {
            Some(mut saved) => {
                saved.adjust = settings.adjust.clone();
                saved.custom_crop = settings.custom_crop;
                self.write_settings(file, &saved)
            }
            None => self.write_settings(file, settings),
        }
    }

    /// Give each of `files` the tone of `from`, and its color too if `color`, see
    /// [`Adjust::with_develop_of`], and say how many frames that was: a frame named twice is
    /// one. Everything else in a frame's sidecar stays as it is, see [`develop_copied`]. A
    /// frame with no sidecar gets one that holds only these choices, and is measured when
    /// it's next opened or saved: see [`saved_settings`].
    ///
    /// Nothing is written unless every frame's sidecar could be read, or is known not to
    /// exist. A write that fails names its frame, and leaves the frames before it changed.
    pub fn copy_develop(
        &self,
        from: &Adjust,
        color: bool,
        files: &[String],
    ) -> Result<usize, String> {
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
            // Only a sidecar that isn't there means a frame that was never opened. One that
            // can't be read right now holds choices, and mustn't be taken for none.
            let stored = match std::fs::read(&path) {
                Ok(bytes) => Some(bytes),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
                Err(e) => return Err(format!("{file}: {e}")),
            };
            let copied = develop_copied(stored.as_deref(), from, color)
                .map_err(|e| format!("{file}: {e}"))?;
            sidecars.push((file, path, copied));
        }
        std::fs::create_dir_all(&self.out_dir).map_err(|e| e.to_string())?;
        for (file, path, bytes) in sidecars {
            reversal_core::write_atomic(&path, &bytes).map_err(|e| format!("{file}: {e}"))?;
        }
        Ok(files.len())
    }

    fn write_settings(&self, file: &str, settings: &Settings) -> std::io::Result<()> {
        std::fs::create_dir_all(&self.out_dir)?;
        reversal_core::write_atomic(&self.sidecar(file), &settings_json(settings))
    }

    fn roll_image(&self, file: &str) -> Result<(Rgb32, invert::Capture), String> {
        let input = self.resolve(file).map_err(|(_, message)| message)?;
        let (scan, capture) =
            reversal_core::decode::decode_with_capture(&input).map_err(|e| e.to_string())?;
        Ok((invert::analysis_image(&scan), capture))
    }

    /// The film base a frame gives on its own: the one picked on it, or the one detected.
    /// Any earlier roll base is left out. Changes nothing.
    pub fn read_roll_base(&self, file: &str) -> Result<RollReading, String> {
        let (small, capture) = self.roll_image(file)?;
        let sidecar = std::fs::read(self.sidecar(file)).ok();
        let (settings, _) = settings_from(sidecar.as_deref(), &small);
        let small = small.straighten(settings.adjust.straighten);
        let reading = |base_rgb, source, picture| RollReading {
            file: file.to_string(),
            base_rgb,
            source,
            picture,
            capture,
        };
        if settings.hints.base.is_some() {
            let hints = Hints {
                base_rgb: None,
                ..settings.hints
            };
            return Ok(reading(
                invert::estimate_on(&small, &hints).base_rgb,
                BaseSource::Picked,
                None,
            ));
        }
        let detected = invert::read_base(&small, &settings.hints);
        let source = match detected.found {
            true => BaseSource::Detected,
            false => BaseSource::Unsure,
        };
        Ok(reading(detected.rgb, source, detected.picture))
    }

    /// What giving a frame its roll's film base needs, read before anything is written.
    pub fn prepare_roll_frame(&self, file: &str, base_rgb: [f32; 3]) -> Result<RollFrame, String> {
        Ok(RollFrame {
            file: file.to_string(),
            small: self.roll_image(file)?.0,
            base_rgb,
        })
    }

    /// Give frames their roll's film base, keeping everything else the user chose, also what
    /// changed while preparing. A base picked by hand on a frame stays.
    pub fn apply_roll_base(&self, frames: &[RollFrame]) -> Result<(), String> {
        for frame in frames {
            let _changing = lock(&self.sidecars);
            let sidecar = std::fs::read(self.sidecar(&frame.file)).ok();
            let (mut settings, _) = settings_from(sidecar.as_deref(), &frame.small);
            settings.hints.base_rgb = Some(frame.base_rgb);
            let straight = frame.small.straighten(settings.adjust.straighten);
            let film = Some(settings.estimate.film);
            settings.estimate = invert::measure_frame(&straight, &settings.hints, film).0;
            self.write_settings(&frame.file, &settings)
                .map_err(|e| format!("{}: {e}", frame.file))?;
        }
        Ok(())
    }

    /// Write a frame's DNG with its remembered settings, or the automatic ones if it has none.
    /// Returns the path, the size in bytes, and anything the user should know.
    pub fn export_frame(&self, file: &str) -> Result<(PathBuf, u64, Option<String>), String> {
        let listing = self.listing();
        let input = listing.resolve(file).map_err(|(_, message)| message)?;
        let out = listing.output_path(file);
        pipeline::replaceable(&out)?;
        let (scan, shot) =
            reversal_core::decode::decode_with_shot(&input).map_err(|e| e.to_string())?;
        let small = invert::analysis_image(&scan);
        let sidecar_path = self.sidecar(file);
        let used = std::fs::read(&sidecar_path).ok();
        let (settings, warning) = settings_from(used.as_deref(), &small);
        std::fs::create_dir_all(&self.out_dir).map_err(|e| e.to_string())?;
        let lossless = Compression::LosslessJpeg;
        let bytes = pipeline::export(&input, scan, shot, &settings, lossless, &out)
            .map_err(|e| e.to_string())?;
        // What's in the DNG, not what's in the sidecar: that may have changed while this ran.
        reversal_core::write_atomic(&self.in_dng(file), &settings_json(&settings))
            .map_err(|e| e.to_string())?;
        Ok((out, bytes, warning))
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
        assert!(folder.listing().unfinished_save().is_empty());
        let files = [
            "a.NEF".to_string(),
            "b.NEF".to_string(),
            "gone.NEF".to_string(),
        ];
        folder.saving_starts(&files);
        // A frame that left the folder since isn't offered.
        assert_eq!(folder.listing().unfinished_save(), ["a.NEF", "b.NEF"]);
        folder.saving_reached("a.NEF");
        assert_eq!(folder.listing().unfinished_save(), ["b.NEF"]);
        // A new folder object reads what the last one left, as after the app was closed.
        assert_eq!(
            Folder::new(folder.dir.clone()).listing().unfinished_save(),
            ["b.NEF"]
        );
        folder.saving_reached("b.NEF");
        folder.saving_reached("gone.NEF");
        assert!(!folder.out_dir.join(SAVING_LIST).exists());
        folder.saving_starts(&files);
        folder.saving_forgotten().unwrap();
        assert!(folder.listing().unfinished_save().is_empty());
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
    fn a_picked_or_detected_base_is_clear_film_to_a_roll() {
        let reading = |source| RollReading {
            file: "a.NEF".to_string(),
            base_rgb: [0.3, 0.4, 0.25],
            source,
            picture: None,
            capture: invert::Capture::default(),
        };
        assert!(reading(BaseSource::Picked).frame_base().found);
        assert!(reading(BaseSource::Detected).frame_base().found);
        assert!(!reading(BaseSource::Unsure).frame_base().found);
    }

    #[test]
    fn a_listing_answers_for_every_frame_from_one_reading_of_the_folder() {
        let temp = TempFolder::new("listing");
        let folder = &temp.0;
        for name in ["b.NEF", "B.dng", "c.RAF", "notes.txt", "c-positive.dng"] {
            std::fs::write(folder.dir.join(name), b"raw").unwrap();
        }
        let listing = folder.listing();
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
        let listing = folder.listing();
        let state = |file: &str| {
            let s = listing.frame_state(file);
            (s.saved, s.edited, s.manual_setup)
        };
        assert_eq!(state("a.NEF"), (true, false, false));
        assert_eq!(state("b.NEF"), (false, true, false));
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

        // An older model's sidecar keeps what it holds, and still says it was measured again.
        let old =
            json!({ "model": 1, "estimate": { "log_range": 3 }, "adjust": { "whites": 9.0 } });
        std::fs::write(folder.sidecar("b.NEF"), old.to_string()).unwrap();
        folder.copy_develop(&from, true, &files[1..]).unwrap();
        let sidecar = std::fs::read(folder.sidecar("b.NEF")).unwrap();
        let kept: serde_json::Value = serde_json::from_slice(&sidecar).unwrap();
        assert_eq!(kept["estimate"], old["estimate"]);
        let (now, warning) = saved_settings(&sidecar, &auto, &small);
        assert_eq!(now.adjust.exposure, -5.0);
        assert!(warning.is_some());

        // A sidecar that can't be read is replaced: it held nothing that could be kept.
        std::fs::write(folder.sidecar("b.NEF"), b"not json").unwrap();
        folder.copy_develop(&from, true, &files[1..]).unwrap();
        let sidecar = std::fs::read(folder.sidecar("b.NEF")).unwrap();
        let (now, warning) = saved_settings(&sidecar, &auto, &small);
        assert_eq!((now.adjust.exposure, warning), (-5.0, None));
        // So is one that is JSON, but not a frame's choices: its frame opens with defaults.
        let odd = json!({ "model": 7, "estimate": "broken", "adjust": { "rotate": 1 } });
        std::fs::write(folder.sidecar("b.NEF"), odd.to_string()).unwrap();
        folder.copy_develop(&from, true, &files[1..]).unwrap();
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
        assert!(failed.starts_with("b.NEF: "), "{failed}");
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
        let old_sidecar = json!({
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
        assert!(warning.is_some());
    }
}

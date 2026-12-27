// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0. If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Decisions that must be made before opening a roll. Listing reports one at a time.
//! Each operation commits its own result, then the page asks again. No separate "done"
//! flag can get ahead of what's actually on disk.

use std::collections::BTreeMap;
use std::io;

use reversal_core::image::NRect;
use reversal_core::invert::MODEL_VERSION;
use serde::{Deserialize, Serialize};

use super::{Folder, RollReading};

/// Raise only when film base readings can no longer be shared with the previous decoder.
/// Changing the gray curves, for example, doesn't invalidate a match.
const MATCH_VERSION: u32 = 1;
const MATCH_FILE: &str = "roll.reversal.json";

/// The area and angle at the time of matching. A later edit to a frame mustn't change
/// where a repeated measurement takes its sample.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Sample {
    pub custom: Option<NRect>,
    pub straighten: f32,
    pub analysis: Option<NRect>,
    pub area_percent: Option<f32>,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Target {
    reference: bool,
    sample: Sample,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct MatchSettings {
    version: u32,
    model: u32,
    frames: BTreeMap<String, Target>,
}

impl MatchSettings {
    pub fn new(readings: &[RollReading], voters: &[bool]) -> Self {
        let frames = readings
            .iter()
            .zip(voters)
            .map(|(reading, &reference)| {
                (
                    reading.file.clone(),
                    Target {
                        reference,
                        sample: reading.sample,
                    },
                )
            })
            .collect();
        Self {
            version: MATCH_VERSION,
            model: MODEL_VERSION,
            frames,
        }
    }
}

#[derive(Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub(crate) enum Migration {
    FilmBase(FilmBaseUpdate),
}

#[derive(Debug, PartialEq, Serialize)]
pub(crate) struct FilmBaseUpdate {
    pub files: Vec<String>,
    reason: Reason,
    references: Option<Vec<String>>,
    #[serde(skip)]
    repeat: Option<MatchSettings>,
}

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
enum Reason {
    Legacy,
    Incompatible,
    Incomplete,
}

impl Folder {
    pub(crate) fn match_record(&self) -> io::Result<Option<Vec<u8>>> {
        let path = self.out_dir.join(MATCH_FILE);
        match std::fs::read(&path) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(e) if e.kind() == io::ErrorKind::NotFound && !path.is_symlink() => Ok(None),
            Err(e) => Err(e),
        }
    }

    pub(super) fn backup_unknown_match(&self, before: Option<&[u8]>) -> io::Result<()> {
        if let Some(bytes) = before {
            if !serde_json::from_slice::<MatchSettings>(bytes)
                .is_ok_and(|record| record.version <= MATCH_VERSION)
            {
                Self::backup(&self.out_dir.join(MATCH_FILE), bytes)?;
            }
        }
        Ok(())
    }

    pub(super) fn write_match(&self, settings: Option<&MatchSettings>) -> io::Result<()> {
        let path = self.out_dir.join(MATCH_FILE);
        match settings {
            Some(settings) => {
                reversal_core::write_atomic(&path, &serde_json::to_vec_pretty(settings)?)
            }
            None => match std::fs::remove_file(path) {
                Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
                result => result,
            },
        }
    }

    /// The frame sidecars tell us who still has a match, including frames now using Detect
    /// or Custom. Never open a path from the roll record or silently add newly imported scans.
    pub(crate) fn migration(&self, matched: Vec<String>) -> Option<Migration> {
        if matched.is_empty() {
            return None;
        }
        let record = self.match_record();
        let saved = record
            .as_ref()
            .ok()
            .and_then(Option::as_ref)
            .and_then(|bytes| serde_json::from_slice::<MatchSettings>(bytes).ok());
        let (reason, repeat) = match saved {
            Some(settings)
                if settings.frames.keys().eq(matched.iter())
                    && settings.frames.values().any(|target| target.reference) =>
            {
                if settings.version == MATCH_VERSION {
                    return None;
                }
                (
                    Reason::Incompatible,
                    (settings.version < MATCH_VERSION).then_some(settings),
                )
            }
            None if matches!(record, Ok(None)) => (Reason::Legacy, None),
            _ => (Reason::Incomplete, None),
        };
        let references = repeat.as_ref().map(|settings| {
            settings
                .frames
                .iter()
                .filter(|(_, target)| target.reference)
                .map(|(file, _)| file.clone())
                .collect()
        });
        Some(Migration::FilmBase(FilmBaseUpdate {
            files: matched,
            reason,
            references,
            repeat,
        }))
    }
}

impl FilmBaseUpdate {
    pub fn accepts(&self, record: &MatchSettings) -> bool {
        record.frames.keys().eq(self.files.iter())
            && self
                .repeat
                .as_ref()
                .is_none_or(|saved| saved.frames == record.frames)
    }

    pub fn samples(&self) -> BTreeMap<String, Sample> {
        self.repeat
            .iter()
            .flat_map(|settings| &settings.frames)
            .map(|(file, target)| (file.clone(), target.sample))
            .collect()
    }
}

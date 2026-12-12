use anyhow::{Result, bail, ensure};
use chrono::{DateTime, Datelike, Days, NaiveDate, TimeZone};
use chrono_tz::Tz;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

// Bound both persisted attachment lists and the work done by a single command.
pub const MAX_ATTACHMENTS: usize = 64;
const MAX_ATTACHMENT_NODES: usize = 4096;

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "PascalCase")]
pub struct ScheduleDay {
    #[serde(deserialize_with = "null_default")]
    pub call_preset: i64,
    pub date: String,
    #[serde(deserialize_with = "null_default")]
    pub subjects: Vec<Subject>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "PascalCase")]
pub struct Subject {
    #[serde(deserialize_with = "null_default")]
    pub appraisal: i64,
    #[serde(deserialize_with = "null_default")]
    pub discipline: String,
    #[serde(deserialize_with = "null_default")]
    pub lecture_hall: i64,
    #[serde(deserialize_with = "null_default")]
    pub mark: i64,
    #[serde(deserialize_with = "null_default")]
    pub pair: i64,
    #[serde(deserialize_with = "null_default")]
    pub subgroup: String,
    #[serde(deserialize_with = "null_default")]
    pub teacher: String,
    #[serde(deserialize_with = "null_default")]
    pub group: String,
    #[serde(deserialize_with = "null_default")]
    pub call_preset: i64,
    #[serde(deserialize_with = "null_default")]
    pub extended_data: ExtendedData,
    #[serde(deserialize_with = "null_default")]
    pub extra_data: ExtraData,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "PascalCase")]
pub struct ExtendedData {
    #[serde(deserialize_with = "null_default")]
    pub pair_type: i64,
    /// Digital platform: the lesson is in a virtual auditorium (distance learning).
    #[serde(default)]
    pub remote: bool,
    /// Digital platform: the teacher set a task; its text and files come separately.
    #[serde(default)]
    pub has_homework: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "PascalCase")]
pub struct ExtraData {
    #[serde(deserialize_with = "null_default")]
    pub lecture_type: i64,
    #[serde(deserialize_with = "null_default")]
    pub sheet: i64,
    #[serde(deserialize_with = "null_default")]
    pub homework: Homework,
}

#[derive(Clone, Debug, Default, Serialize, PartialEq)]
#[serde(rename_all = "PascalCase")]
pub struct Homework {
    pub task: Option<String>,
    pub deadline: Option<String>,
    pub webinar: Option<String>,
    pub files: Vec<i64>,
}

pub fn null_default<'de, D, T>(d: D) -> std::result::Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de> + Default,
{
    Ok(Option::<T>::deserialize(d)?.unwrap_or_default())
}

impl<'de> Deserialize<'de> for Homework {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        let v = Value::deserialize(deserializer)?;
        Ok(Self {
            task: v["Task"].as_str().map(Into::into),
            deadline: v["Deadline"].as_str().map(Into::into),
            webinar: v["Webinar"].as_str().map(Into::into),
            files: attachment_ids(&v).map_err(serde::de::Error::custom)?,
        })
    }
}

pub fn positive_id(v: &Value) -> Option<i64> {
    v.as_i64()
        .or_else(|| v.as_str()?.trim().parse().ok())
        .filter(|n| *n > 0)
}

pub fn attachment_ids(value: &Value) -> Result<Vec<i64>> {
    fn collect(
        v: &Value,
        out: &mut Vec<i64>,
        seen: &mut HashSet<i64>,
        nodes: &mut usize,
        depth: usize,
    ) -> Result<()> {
        ensure!(depth <= 32, "attachment nesting exceeds limit");
        ensure!(
            *nodes < MAX_ATTACHMENT_NODES,
            "attachment structure exceeds limit"
        );
        *nodes += 1;
        match v {
            Value::Array(values) => {
                for v in values {
                    collect(v, out, seen, nodes, depth + 1)?;
                }
            }
            Value::Object(map) => {
                for key in [
                    "ID",
                    "Id",
                    "id",
                    "FileID",
                    "fileID",
                    "fileId",
                    "DocumentID",
                    "documentID",
                    "documentId",
                    "DocID",
                    "docID",
                    "UserFileID",
                    "File",
                    "file",
                    "Document",
                    "document",
                    "Attachment",
                    "attachment",
                    "UserFile",
                    "userFile",
                ] {
                    if let Some(v) = map.get(key) {
                        collect(v, out, seen, nodes, depth + 1)?;
                    }
                }
            }
            _ => {
                if let Some(id) = positive_id(v)
                    && seen.insert(id)
                {
                    ensure!(
                        out.len() < MAX_ATTACHMENTS,
                        "too many attachments (maximum {MAX_ATTACHMENTS})"
                    );
                    out.push(id);
                }
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let mut nodes = 0;
    for key in [
        "Files",
        "FileIDs",
        "FileID",
        "DocumentID",
        "File",
        "Document",
        "Documents",
        "Attachments",
    ] {
        collect(&value[key], &mut out, &mut seen, &mut nodes, 0)?;
    }
    Ok(out)
}

/// Deduplicate before counting, and stop before allocating or requesting an oversized batch.
pub fn limited_file_ids(ids: impl IntoIterator<Item = i64>) -> Result<Vec<i64>> {
    let mut seen = HashSet::new();
    for id in ids.into_iter().filter(|id| *id > 0) {
        seen.insert(id);
        ensure!(
            seen.len() <= MAX_ATTACHMENTS,
            "too many file references (maximum {MAX_ATTACHMENTS})"
        );
    }
    let mut ids: Vec<_> = seen.into_iter().collect();
    ids.sort_unstable();
    Ok(ids)
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "PascalCase")]
pub struct Hall {
    #[serde(rename = "ID", deserialize_with = "null_default")]
    pub id: i64,
    #[serde(deserialize_with = "null_default")]
    pub number: String,
    #[serde(deserialize_with = "null_default")]
    pub building: String,
}

impl Hall {
    pub fn parts(&self) -> (&str, &str) {
        if !self.building.is_empty() {
            (self.number.as_str(), self.building.as_str())
        } else if let Some((num, b)) = self.number.split_once(" (")
            && let Some(b) = b.strip_suffix(')')
            && !b.is_empty()
        {
            (num, b)
        } else {
            (self.number.as_str(), "")
        }
    }

    pub fn display(&self, show_building: bool) -> String {
        let (num, b) = self.parts();
        if show_building && !b.is_empty() {
            format!("{num} ({b})")
        } else {
            num.to_string()
        }
    }
}
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "PascalCase")]
pub struct Call {
    #[serde(deserialize_with = "null_default")]
    pub r#break: i64,
    #[serde(deserialize_with = "null_default")]
    pub duration: i64,
    #[serde(deserialize_with = "null_default")]
    pub pair_number: i64,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "PascalCase")]
pub struct Preset {
    #[serde(rename = "ID", deserialize_with = "null_default")]
    pub id: i64,
    #[serde(deserialize_with = "null_default")]
    pub begin: String,
    #[serde(deserialize_with = "null_default")]
    pub call_set: Vec<Call>,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "PascalCase")]
pub struct PairType {
    #[serde(rename = "ID", deserialize_with = "null_default")]
    pub id: i64,
    #[serde(deserialize_with = "null_default")]
    pub name: String,
    #[serde(deserialize_with = "null_default")]
    pub billing_type: String,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct Absence {
    #[serde(deserialize_with = "null_default")]
    pub caption: String,
    #[serde(deserialize_with = "null_default")]
    pub digit: i64,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct Document {
    #[serde(rename = "ID", deserialize_with = "null_default")]
    pub id: i64,
    #[serde(deserialize_with = "null_default")]
    pub caption: String,
    #[serde(deserialize_with = "null_default")]
    pub icon: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct ReferenceData {
    pub halls: HashMap<i64, Hall>,
    pub presets: HashMap<i64, Preset>,
    pub types: HashMap<i64, PairType>,
    pub absence: HashMap<i64, String>,
}

impl ReferenceData {
    pub fn is_empty(&self) -> bool {
        self.halls.is_empty()
            && self.presets.is_empty()
            && self.types.is_empty()
            && self.absence.is_empty()
    }

    /// Add or replace entries from `other`; returns whether anything changed.
    pub fn merge(&mut self, other: ReferenceData) -> bool {
        fn absorb<V: PartialEq>(into: &mut HashMap<i64, V>, from: HashMap<i64, V>) -> bool {
            let mut changed = false;
            for (id, value) in from {
                if into.get(&id) != Some(&value) {
                    into.insert(id, value);
                    changed = true;
                }
            }
            changed
        }
        // Non-short-circuiting `|`: every map must be merged.
        absorb(&mut self.halls, other.halls)
            | absorb(&mut self.presets, other.presets)
            | absorb(&mut self.types, other.types)
            | absorb(&mut self.absence, other.absence)
    }
}

/// A signed-in site session, persisted (sealed) so it survives restarts. The site extends
/// it by 30 days on every use; there is no expiry to track on our side.
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct SessionRecord {
    /// Cookie header for the site: `name=value` pairs joined by `; `.
    pub cookie: String,
    pub session_id: String,
    pub group: i64,
    pub subgroup: String,
    pub teacher: String,
    pub branch: String,
    pub personal_endpoint: String,
    pub group_endpoint: String,
}

/// The cookies authenticate the account: keep them out of logs.
impl std::fmt::Debug for SessionRecord {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SessionRecord")
            .field("cookie", &"<redacted>")
            .field("group", &self.group)
            .field("teacher", &!self.teacher.is_empty())
            .finish_non_exhaustive()
    }
}

/// A student's personal timetable lists only their own subgroup's split lessons, so one
/// subgroup alone is conclusive; none or both prove nothing.
pub fn infer_subgroup(days: &[ScheduleDay]) -> Option<&'static str> {
    let mut found = None;
    for subject in days.iter().flat_map(|d| &d.subjects) {
        match (personal_subgroup(&subject.subgroup), found) {
            (Some(sub), None) => found = Some(sub),
            (Some(sub), Some(seen)) if sub != seen => return None,
            _ => (),
        }
    }
    found
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct View {
    pub date: NaiveDate,
    pub week_start: NaiveDate,
    pub group: Option<i64>,
    pub subgroup: String,
    pub show_all: bool,
    pub week_offset: i32,
    pub screen: Screen,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq)]
pub enum Screen {
    #[default]
    Schedule,
    Weeks,
    GroupInput,
    Subgroup,
}

impl View {
    pub fn own(a: &crate::storage::Account, date: NaiveDate) -> Self {
        Self {
            date,
            week_start: week_start(date),
            group: None,
            subgroup: a.subgroup.clone(),
            show_all: a.show_all,
            week_offset: 0,
            screen: Screen::Schedule,
        }
    }
    pub fn week(&self) -> NaiveDate {
        self.week_start
    }
    pub fn select_date(&mut self, date: NaiveDate) {
        self.date = date;
        self.week_start = week_start(date);
    }
    pub fn scope(&self, a: &crate::storage::Account) -> String {
        if let Some(group) = self.group {
            format!("group:{group}")
        } else if !a.teacher_hash.is_empty() {
            format!("teacher:{}", a.teacher_hash)
        } else if self.show_all || self.subgroup != a.personal_subgroup {
            format!("group:{}", a.group_id)
        } else {
            "personal".into()
        }
    }
}

pub fn personal_subgroup(value: &str) -> Option<&'static str> {
    match value.to_lowercase().replace([' ', '_', '-'], "").as_str() {
        "1"
        | "left"
        | "first"
        | "one"
        | "первая"
        | "первый"
        | "1я"
        | "1ая"
        | "1ый"
        | "1подгруппа"
        | "1яподгруппа"
        | "1аяподгруппа"
        | "подгруппа1" => Some("left"),
        "2"
        | "right"
        | "second"
        | "two"
        | "вторая"
        | "второй"
        | "2я"
        | "2ая"
        | "2ой"
        | "2подгруппа"
        | "2яподгруппа"
        | "2аяподгруппа"
        | "подгруппа2" => Some("right"),
        _ => None,
    }
}

pub fn subgroup_label(value: &str) -> &'static str {
    match personal_subgroup(value) {
        Some("left") => "1 подгруппа",
        Some("right") => "2 подгруппа",
        _ => "общая",
    }
}

pub fn visible_subjects_scoped<'a>(
    day: &'a ScheduleDay,
    view: &View,
    teacher: bool,
    is_personal: bool,
) -> Vec<&'a Subject> {
    day.subjects
        .iter()
        .filter(|s| {
            teacher
                || is_personal
                || view.show_all
                || personal_subgroup(&s.subgroup).is_none_or(|sub| sub == view.subgroup)
        })
        .collect()
}

pub fn visible_subjects<'a>(day: &'a ScheduleDay, view: &View, teacher: bool) -> Vec<&'a Subject> {
    visible_subjects_scoped(day, view, teacher, false)
}

pub fn non_school_day_scoped(
    day: &ScheduleDay,
    view: &View,
    teacher: bool,
    is_personal: bool,
) -> bool {
    visible_subjects_scoped(day, view, teacher, is_personal).is_empty()
}

pub fn non_school_day(day: &ScheduleDay, view: &View, teacher: bool) -> bool {
    non_school_day_scoped(day, view, teacher, false)
}

mod date;
mod legacy;
mod schedule;
mod seroval;

pub use date::*;
pub use legacy::parse_schedule;
pub use schedule::*;
pub use seroval::*;

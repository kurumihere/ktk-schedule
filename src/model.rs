//! Timetable records shared by the KTK client, offline cache and message renderer.

use anyhow::{Result, ensure};
use chrono::{DateTime, Datelike, Days, NaiveDate, TimeZone};
use chrono_tz::Tz;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

pub(crate) const PAIR_NUMBERS: std::ops::RangeInclusive<i64> = 1..=100;
pub(crate) const GROUP_IDS: std::ops::RangeInclusive<i64> = 1..=100_000;
pub(crate) const WEEKS_PER_PAGE: i32 = 5;

/// Lessons and the bell preset assigned to one site date.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "PascalCase")]
pub struct ScheduleDay {
    #[serde(deserialize_with = "null_default")]
    pub call_preset: i64,
    pub date: String,
    #[serde(deserialize_with = "null_default")]
    pub subjects: Vec<Subject>,
}

// Use only for records where every field treats an explicit null like a missing value.
macro_rules! nullable_record {
    ($(#[$attr:meta])* pub struct $name:ident {
        $($(#[$field_attr:meta])* pub $field:ident: $ty:ty),+ $(,)?
    }) => {
        $(#[$attr])*
        #[derive(Clone, Debug, Default, Serialize, Deserialize)]
        #[serde(default, rename_all = "PascalCase")]
        pub struct $name {
            $(
                $(#[$field_attr])*
                #[serde(deserialize_with = "null_default")]
                pub $field: $ty,
            )+
        }
    };
}

nullable_record! {
    /// One lesson in a teaching slot. Parallel subgroups can share a slot number.
    #[derive(PartialEq)]
    pub struct Subject {
        pub appraisal: i64,
        pub discipline: String,
        pub lecture_hall: i64,
        pub mark: i64,
        pub pair: i64,
        pub subgroup: String,
        pub teacher: String,
        pub group: String,
        pub extended_data: ExtendedData,
        pub extra_data: ExtraData,
    }
}

/// Lesson type and availability flags supplied with the week.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "PascalCase")]
pub struct ExtendedData {
    #[serde(deserialize_with = "null_default")]
    pub pair_type: i64,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub billing_type: String,
    #[serde(default)]
    pub remote: bool,
    #[serde(default)]
    pub has_homework: bool,
}

nullable_record! {
    /// Journal identity and the details loaded separately for this lesson.
    #[derive(PartialEq)]
    pub struct ExtraData {
        pub sheet: i64,
        pub homework: Homework,
    }
}

/// Treat an explicit JSON null like a missing field on nullable site records.
pub fn null_default<'de, D, T>(d: D) -> std::result::Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de> + Default,
{
    Ok(Option::<T>::deserialize(d)?.unwrap_or_default())
}

/// Accept a positive numeric identifier or its decimal string representation.
pub fn positive_id(v: &Value) -> Option<i64> {
    v.as_i64()
        .or_else(|| v.as_str()?.trim().parse().ok())
        .filter(|n| *n > 0)
}

/// Session expiry is managed by the site.
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct SessionRecord {
    /// Cookie header for the site: `name=value` pairs joined by `; `.
    pub cookie: String,
    pub session_id: String,
    pub group: i64,
    pub subgroup: String,
    pub teacher: String,
    pub personal_endpoint: String,
    pub group_endpoint: String,
}

/// Omit authentication cookies from debug output.
impl std::fmt::Debug for SessionRecord {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SessionRecord")
            .field("cookie", &"<redacted>")
            .field("group", &self.group)
            .field("teacher", &!self.teacher.is_empty())
            .finish_non_exhaustive()
    }
}

mod attachments;
mod date;
mod references;
mod schedule;
mod seroval;
mod view;

pub use attachments::*;
pub use date::*;
pub use references::*;
pub use schedule::*;
pub use seroval::*;
pub use view::*;

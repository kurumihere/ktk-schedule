//! Resolve account preferences and per-message overrides into a timetable scope.

use super::*;

/// Subgroup inference requires exactly one distinct subgroup.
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

/// Navigation and subgroup state for one Telegram message.
///
/// An explicit group selects a group schedule even when its number matches
/// the account's own group. This keeps inline results separate from private data.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct View {
    pub date: NaiveDate,
    pub group: Option<i64>,
    pub subgroup: String,
    pub show_all: bool,
    pub week_offset: i32,
    pub screen: Screen,
}

/// The panel currently associated with a saved message.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq)]
pub enum Screen {
    #[default]
    Schedule,
    Weeks,
    GroupInput,
}

/// The KTK endpoint and cache partition used to fetch a week.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum ScheduleScope {
    Student,
    Teacher,
    Group(i64),
}

impl View {
    /// Start a private view using the saved subgroup filter and the requested date.
    pub fn own(a: &crate::storage::Account, date: NaiveDate) -> Self {
        Self {
            date,
            group: None,
            subgroup: a.subgroup.clone(),
            show_all: a.show_all,
            week_offset: 0,
            screen: Screen::Schedule,
        }
    }

    /// Return the Monday used as this view's cache key.
    pub fn week(&self) -> NaiveDate {
        week_start(self.date)
    }

    /// Use a group timetable for explicit groups and alternate subgroup filters.
    ///
    /// An account without a group can still load its personal timetable.
    pub fn scope(&self, a: &crate::storage::Account) -> ScheduleScope {
        if let Some(group) = self.group {
            ScheduleScope::Group(group)
        } else if !a.teacher_hash.is_empty() {
            ScheduleScope::Teacher
        } else if let Some(group) = a.group_id
            && (self.show_all || self.subgroup != a.personal_subgroup)
        {
            ScheduleScope::Group(group)
        } else {
            ScheduleScope::Student
        }
    }
}

/// Normalize the site's numeric and textual subgroup labels.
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

/// Resolve a button value and preserve the last single subgroup when showing both.
pub(crate) fn subgroup_choice(
    choice: &str,
    current: &str,
    personal: Option<&str>,
) -> Option<(String, bool)> {
    match choice {
        "left" | "right" => Some((choice.into(), false)),
        "all" => Some((current.into(), true)),
        "personal" => Some((personal?.into(), false)),
        _ => None,
    }
}

/// Distinguish an unknown personal subgroup from a lesson shared by both groups.
pub fn subgroup_label(value: &str) -> &'static str {
    match personal_subgroup(value) {
        Some("left") => crate::messages::SUB_ONE,
        Some("right") => crate::messages::SUB_TWO,
        _ if value.is_empty() => "подгруппа не определена",
        _ => "общая",
    }
}

/// Personal and teacher timetables are already filtered by the site.
pub(crate) fn visible(subject: &Subject, view: &View, unfiltered: bool) -> bool {
    unfiltered
        || view.show_all
        || personal_subgroup(&subject.subgroup).is_none_or(|sub| sub == view.subgroup)
}

/// Borrow lessons in site order, keeping common lessons for either subgroup.
pub fn visible_subjects<'a>(
    day: &'a ScheduleDay,
    view: &View,
    unfiltered: bool,
) -> Vec<&'a Subject> {
    day.subjects
        .iter()
        .filter(|s| visible(s, view, unfiltered))
        .collect()
}

/// Return whether this view has no lessons, without allocating a list.
pub fn non_school_day(day: &ScheduleDay, view: &View, unfiltered: bool) -> bool {
    !day.subjects.iter().any(|s| visible(s, view, unfiltered))
}

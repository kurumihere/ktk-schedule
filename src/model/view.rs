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

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct View {
    pub date: NaiveDate,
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
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum ScheduleScope {
    Student,
    Teacher,
    Group(i64),
}

impl View {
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
    pub fn week(&self) -> NaiveDate {
        week_start(self.date)
    }
    pub fn select_date(&mut self, date: NaiveDate) {
        self.date = date;
    }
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

pub fn subgroup_label(value: &str) -> &'static str {
    match personal_subgroup(value) {
        Some("left") => crate::messages::SUB_ONE,
        Some("right") => crate::messages::SUB_TWO,
        _ if value.is_empty() => "подгруппа не определена",
        _ => "общая",
    }
}

pub(crate) fn visible(subject: &Subject, view: &View, teacher: bool, is_personal: bool) -> bool {
    teacher
        || is_personal
        || view.show_all
        || personal_subgroup(&subject.subgroup).is_none_or(|sub| sub == view.subgroup)
}

pub fn visible_subjects_scoped<'a>(
    day: &'a ScheduleDay,
    view: &View,
    teacher: bool,
    is_personal: bool,
) -> Vec<&'a Subject> {
    day.subjects
        .iter()
        .filter(|s| visible(s, view, teacher, is_personal))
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
    !day.subjects
        .iter()
        .any(|s| visible(s, view, teacher, is_personal))
}

pub fn non_school_day(day: &ScheduleDay, view: &View, teacher: bool) -> bool {
    non_school_day_scoped(day, view, teacher, false)
}

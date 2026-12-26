//! Inline keyboards for schedule navigation and subgroup selection.

use super::*;

pub(super) fn selected(active: bool, text: impl Into<String>) -> String {
    let text = text.into();
    if active { format!("✅ {text}") } else { text }
}

/// Use the same filter choices in settings and on the timetable.
pub(super) fn subgroup_buttons(prefix: &str, subgroup: &str, show_all: bool) -> [Button; 3] {
    let active = if show_all { "all" } else { subgroup };
    [
        ("left", crate::messages::SUB_ONE),
        ("right", crate::messages::SUB_TWO),
        ("all", crate::messages::BOTH),
    ]
    .map(|(choice, label)| {
        button(
            selected(active == choice, label),
            format!("{prefix}:subgroup:{choice}"),
        )
    })
}

/// Build controls for the selected scope and list visible days of the displayed week.
pub fn schedule_keyboard(
    days: &[ScheduleDay],
    view: &View,
    today: NaiveDate,
    tz: Tz,
    files: usize,
    account: &Account,
) -> Keyboard {
    let teacher = !account.teacher_hash.is_empty();
    let is_personal = view.scope(account) == ScheduleScope::Student;
    let selected_today = view.date == today;
    let can_move = |delta| shift(view.date, delta).is_ok_and(|date| within_reach(date, today));
    let mut rows = vec![
        vec![
            button("⬅️ неделя", "schedule:week:prev"),
            button(render::week_label(view.week()), "schedule:week:select"),
            button("неделя ➡️", "schedule:week:next"),
        ],
        vec![
            button(if can_move(-1) { "⬅️" } else { "·" }, "schedule:prev"),
            button(
                if selected_today {
                    crate::messages::REFRESH
                } else {
                    crate::messages::TODAY
                },
                if selected_today {
                    "schedule:refresh"
                } else {
                    "schedule:today"
                },
            ),
            button(if can_move(1) { "➡️" } else { "·" }, "schedule:next"),
        ],
    ];
    if view.group.is_some() {
        rows.push(vec![
            button(
                if account.group_id.is_none() {
                    "Своё расписание"
                } else {
                    "Своя группа"
                },
                "schedule:my",
            ),
            button(crate::messages::OTHER_GROUP, "schedule:group:select"),
        ]);
    } else {
        let mut row = vec![button("Расписание группы", "schedule:group:select")];
        if !teacher && !is_personal && account.personal_subgroup.is_empty() {
            row.insert(
                0,
                button(
                    crate::messages::PERSONAL_SCHEDULE,
                    "schedule:subgroup:personal",
                ),
            );
        }
        rows.push(row);
    }
    if !teacher && (view.group.is_some() || account.group_id.is_some()) {
        rows.push(subgroup_buttons("schedule", &view.subgroup, view.show_all).into());
    }
    if files > 0 {
        rows.push(vec![button(
            format!("Скачать файлы ({files})"),
            "schedule:download",
        )]);
    }
    for day in days {
        let Some(date) = day_date(&day.date, tz) else {
            continue;
        };
        if week_start(date) != view.week()
            || !within_reach(date, today)
            || non_school_day(day, view, teacher || is_personal)
        {
            continue;
        }
        let label = selected(date == view.date, render::short_day(date));
        rows.push(vec![button(label, format!("schedule:day:{date}"))]);
    }
    rows.push(vec![button(crate::messages::MENU_BUTTON, "menu:home")]);
    Keyboard::new(rows)
}

/// Center a page of academic weeks on the selected Monday plus the paging offset.
pub fn week_keyboard(view: &View, tz: Tz) -> Result<Keyboard> {
    let center = shift(view.week(), i64::from(view.week_offset) * 7)?;
    let mut rows = vec![vec![
        button("⬅️", "schedule:week:page:-1"),
        button(crate::messages::BACK, "schedule:back"),
        button("➡️", "schedule:week:page:1"),
    ]];
    let radius = i64::from(WEEKS_PER_PAGE / 2);
    for delta in -radius..=radius {
        let date = shift(center, delta * 7)?;
        rows.push(vec![button(
            selected(date == view.week(), render::week_label(date)),
            format!("schedule:week:open:{}", week_millis(date, tz)?),
        )]);
    }
    rows.push(vec![button("Текущая неделя", "schedule:week:today")]);
    Ok(Keyboard::new(rows))
}

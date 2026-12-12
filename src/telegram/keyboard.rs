use super::*;

pub fn schedule_keyboard(
    days: &[ScheduleDay],
    view: &View,
    today: NaiveDate,
    tz: Tz,
    files: usize,
    teacher: bool,
    is_personal: bool,
) -> Keyboard {
    let index = days
        .iter()
        .position(|d| day_date(&d.date, tz) == Some(view.date));
    let selected_today = view.date == today;
    let can_move = |delta| shift(view.date, delta).is_ok_and(|date| within_reach(date, today));
    let mut rows = vec![
        vec![
            button("⬅️ неделя", "schedule:week:prev"),
            button(render::week_label(view.week()), "schedule:week:select"),
            button("неделя ➡️", "schedule:week:next"),
        ],
        vec![
            button(if can_move(-1) { "⬅️" } else { "⛔" }, "schedule:prev"),
            button(
                if selected_today {
                    "🔄 Обновить"
                } else {
                    "Сегодня"
                },
                if selected_today {
                    "schedule:refresh"
                } else {
                    "schedule:today"
                },
            ),
            button(if can_move(1) { "➡️" } else { "⛔" }, "schedule:next"),
        ],
    ];
    if view.group.is_some() {
        rows.push(vec![
            button(
                if teacher {
                    "👤 Своё расписание"
                } else {
                    "🏠 Своя группа"
                },
                "schedule:my",
            ),
            button("🔍 Другая группа", "schedule:group:select"),
        ]);
    } else {
        rows.push(vec![button(
            "🔍 Расписание группы",
            "schedule:group:select",
        )]);
    }
    if !teacher {
        rows.push(vec![
            button(
                if !view.show_all && view.subgroup == "left" {
                    "✅ 1 подгруппа"
                } else {
                    "1 подгруппа"
                },
                "schedule:subgroup:left",
            ),
            button(
                if !view.show_all && view.subgroup == "right" {
                    "✅ 2 подгруппа"
                } else {
                    "2 подгруппа"
                },
                "schedule:subgroup:right",
            ),
            button(
                if view.show_all {
                    "✅ Обе"
                } else {
                    "Обе"
                },
                "schedule:subgroup:all",
            ),
        ]);
    }
    if files > 0 {
        rows.push(vec![button(
            format!("📎 Скачать файлы ({files})"),
            "schedule:download",
        )]);
    }
    // Days without pairs get no button; `schedule:day:{i}` keeps the index into `days`.
    for (i, day) in days
        .iter()
        .enumerate()
        .filter(|(_, day)| !non_school_day_scoped(day, view, teacher, is_personal))
    {
        let label = format!(
            "{}{}",
            if index == Some(i) { "✅ " } else { "" },
            render::short_day(day, tz)
        );
        rows.push(vec![button(label, format!("schedule:day:{i}"))]);
    }
    Keyboard::new(rows)
}

pub fn week_keyboard(view: &View, tz: Tz) -> Result<Keyboard> {
    let center = shift(view.week(), i64::from(view.week_offset) * 7)?;
    let mut rows = vec![vec![
        button("⬅️", "schedule:week:page:-1"),
        button("Назад", "schedule:back"),
        button("➡️", "schedule:week:page:1"),
    ]];
    for delta in -2..=2 {
        let date = shift(center, delta * 7)?;
        rows.push(vec![button(
            format!(
                "{}{}",
                if date == view.week() { "✅ " } else { "" },
                render::week_label(date)
            ),
            format!("schedule:week:open:{}", week_millis(date, tz)?),
        )]);
    }
    rows.push(vec![button("Текущая неделя", "schedule:week:today")]);
    Ok(Keyboard::new(rows))
}

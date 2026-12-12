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
            button(tr!(PREV_WEEK), "schedule:week:prev"),
            button(render::week_label(view.week()), "schedule:week:select"),
            button(tr!(NEXT_WEEK), "schedule:week:next"),
        ],
        vec![
            button(if can_move(-1) { "<-" } else { "⛔" }, "schedule:prev"),
            button(
                if selected_today {
                    tr!(REFRESH)
                } else {
                    tr!(TODAY)
                },
                if selected_today {
                    "schedule:refresh"
                } else {
                    "schedule:today"
                },
            ),
            button(if can_move(1) { "->" } else { "⛔" }, "schedule:next"),
        ],
    ];
    if view.group.is_some() {
        rows.push(vec![
            button(
                if teacher {
                    tr!(MY_SCHEDULE)
                } else {
                    tr!(MY_GROUP)
                },
                "schedule:my",
            ),
            button(tr!(OTHER_GROUP), "schedule:group:select"),
        ]);
    } else {
        rows.push(vec![button(tr!(GROUP_SCHEDULE), "schedule:group:select")]);
    }
    if !teacher {
        let label = |active: bool, text: &str| {
            if active {
                format!("✅ {text}")
            } else {
                text.to_owned()
            }
        };
        rows.push(vec![
            button(
                label(!view.show_all && view.subgroup == "left", tr!(SUB_ONE)),
                "schedule:subgroup:left",
            ),
            button(
                label(!view.show_all && view.subgroup == "right", tr!(SUB_TWO)),
                "schedule:subgroup:right",
            ),
            button(label(view.show_all, tr!(BOTH)), "schedule:subgroup:all"),
        ]);
    }
    if files > 0 {
        rows.push(vec![button(
            tr!(DOWNLOAD, files = files),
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
    rows.push(vec![button(tr!(MENU_BUTTON), "menu:home")]);
    Keyboard::new(rows)
}

pub fn week_keyboard(view: &View, tz: Tz) -> Result<Keyboard> {
    let center = shift(view.week(), i64::from(view.week_offset) * 7)?;
    let mut rows = vec![vec![
        button("<-", "schedule:week:page:-1"),
        button(tr!(BACK), "schedule:back"),
        button("->", "schedule:week:page:1"),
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
    rows.push(vec![button(tr!(CURRENT_WEEK), "schedule:week:today")]);
    Ok(Keyboard::new(rows))
}

use super::time::write_time;
use super::*;

#[derive(Default)]
pub struct Assets {
    pub documents: HashMap<i64, Document>,
}

fn lesson_label(name: &str) -> &str {
    let name = name.trim();
    match name.to_lowercase().as_str() {
        "теоретическое занятие" | "теория" => tr!(LESSON_THEORY),
        "практическое занятие" | "практика" => tr!(LESSON_PRACTICE),
        "лабораторная работа" | "лабораторное занятие" => {
            tr!(LESSON_LAB)
        }
        "лекция" => tr!(LESSON_LECTURE),
        "экзамен" => tr!(LESSON_EXAM),
        "зачет" | "зачёт" => tr!(LESSON_CREDIT),
        "дифференцированный зачет" | "дифференцированный зачёт" =>
        {
            tr!(LESSON_GRADED_CREDIT)
        }
        "семинар" => tr!(LESSON_SEMINAR),
        "консультация" => tr!(LESSON_CONSULTATION),
        "самостоятельная работа" => tr!(LESSON_INDEPENDENT),
        _ => name,
    }
}

fn write_assessment(out: &mut String, grade: i64, mark: i64) {
    let suffix = match mark {
        128 => "+",
        256 => "-",
        _ => "",
    };
    if grade != 0 {
        writeln!(out, "{}: {grade}{suffix}", tr!(GRADE)).unwrap();
    } else if !suffix.is_empty() {
        writeln!(out, "{}: {suffix}", tr!(GRADE)).unwrap();
    }
    if mark != 0 && suffix.is_empty() {
        let attendance = match mark {
            16 => "Н".into(),
            32 => "О".into(),
            other => other.to_string(),
        };
        writeln!(out, "{}: {attendance}", tr!(MARK)).unwrap();
    }
}

fn format_deadline(value: &str, tz: Tz) -> String {
    if let Ok(time) = DateTime::parse_from_rfc3339(value) {
        time.with_timezone(&tz).format("%d.%m.%Y %H:%M").to_string()
    } else if let Ok(date) = value.parse::<NaiveDate>() {
        date.format("%d.%m.%Y").to_string()
    } else {
        value.to_owned()
    }
}

pub fn schedule(
    day: &ScheduleDay,
    view: &View,
    refs: &ReferenceData,
    assets: &Assets,
    teacher: bool,
    is_personal: bool,
    now: DateTime<Tz>,
) -> String {
    render_day(
        day,
        view,
        refs,
        Audience::Private { assets, teacher },
        is_personal,
        now,
    )
}

/// Shared schedules exclude marks, assignments and files.
pub fn shared_schedule(
    day: &ScheduleDay,
    view: &View,
    refs: &ReferenceData,
    now: DateTime<Tz>,
) -> String {
    render_day(day, view, refs, Audience::Shared, false, now)
}

enum Audience<'a> {
    Private { assets: &'a Assets, teacher: bool },
    Shared,
}

fn render_day(
    day: &ScheduleDay,
    view: &View,
    refs: &ReferenceData,
    audience: Audience<'_>,
    is_personal: bool,
    now: DateTime<Tz>,
) -> String {
    let teacher = matches!(audience, Audience::Private { teacher: true, .. });
    let date = day_date(&day.date, now.timezone());
    let today = date == Some(now.date_naive());
    let label = date
        .map(|d| d.format("%d.%m.%Y").to_string())
        .unwrap_or_else(|| day.date.clone());
    let mut out = format!(
        "{}{label}\n\n",
        if today {
            format!("{} | ", tr!(TODAY))
        } else {
            String::new()
        }
    );
    let subjects = visible_subjects_scoped(day, view, teacher, is_personal);
    let last = subjects
        .iter()
        .map(|s| s.pair)
        .max()
        .unwrap_or(0)
        .clamp(0, 100);
    if last == 0 {
        out.push_str(no_pairs_note(date, today));
        return out;
    }
    let mut buildings = HashSet::new();
    for s in &subjects {
        if let Some(h) = refs.halls.get(&s.lecture_hall) {
            let (_, b) = h.parts();
            if !b.is_empty() {
                buildings.insert(b);
            }
        }
    }
    let show_building = buildings.len() > 1;
    let times = refs
        .presets
        .get(&day.call_preset)
        .map(timings)
        .unwrap_or_default();
    for pair in 1..=last {
        let mut items = subjects.iter().filter(|s| s.pair == pair).peekable();
        let slot = times.get(&pair);
        let write_pair_header = |out: &mut String| {
            out.push_str(&tr!(PAIR, pair = pair));
            if let Some((start, end)) = slot {
                write!(out, " [{} {}]", end - start, tr!(MINUTE)).unwrap();
            }
        };
        if items.peek().is_none() {
            write_pair_header(&mut out);
            writeln!(out, " | {}", tr!(EMPTY)).unwrap();
            write_time(&mut out, slot, None, false, now);
            out.push('\n');
        }
        for s in items {
            write_pair_header(&mut out);
            if view.show_all
                && let Some(sub) = personal_subgroup(&s.subgroup)
            {
                write!(out, " [{}]", if sub == "left" { 1 } else { 2 }).unwrap();
            }
            writeln!(out, " | {}", s.discipline).unwrap();
            let kind = refs
                .types
                .get(&s.extended_data.pair_type)
                .map(|t| lesson_label(&t.name))
                .filter(|name| !name.is_empty());
            write_time(&mut out, slot, kind, today, now);
            if matches!(audience, Audience::Private { teacher: false, .. }) {
                write_assessment(&mut out, s.appraisal, s.mark);
            }
            if !teacher {
                if !s.teacher.is_empty() {
                    writeln!(out, "{}", s.teacher).unwrap();
                }
            } else if !s.group.is_empty() {
                writeln!(out, "{}: {}", tr!(GROUP), s.group).unwrap();
            }
            if s.extended_data.remote {
                writeln!(out, "{}: {}", tr!(ROOM), tr!(ONLINE)).unwrap();
            } else if s.lecture_hall > 0 || refs.halls.contains_key(&s.lecture_hall) {
                writeln!(
                    out,
                    "{}: {}",
                    tr!(ROOM),
                    refs.halls
                        .get(&s.lecture_hall)
                        .filter(|h| !h.number.is_empty())
                        .map(|h| h.display(show_building))
                        .unwrap_or_else(|| s.lecture_hall.to_string())
                )
                .unwrap();
            }
            let h = &s.extra_data.homework;
            if let Audience::Private { .. } = audience {
                write_detail(&mut out, tr!(TASK), h.task.as_deref());
                if let Some(value) = h
                    .deadline
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    writeln!(
                        out,
                        "{}: {}",
                        tr!(DEADLINE),
                        format_deadline(value, now.timezone())
                    )
                    .unwrap();
                }
            }
            write_detail(&mut out, tr!(WEBINAR), h.webinar.as_deref());
            if let Audience::Private { assets, .. } = audience {
                let n = h.files.len();
                if n > 0 {
                    writeln!(out, "{}", tr!(FILE_COUNT, count = n)).unwrap();
                    if n <= 20 {
                        for id in &h.files {
                            if let Some(doc) = assets.documents.get(id) {
                                write_filename(&mut out, &doc.caption);
                            }
                        }
                    }
                }
            }
            out.push('\n');
        }
    }
    out.trim_end().into()
}

fn write_detail(out: &mut String, label: &str, value: Option<&str>) {
    if let Some(value) = value.map(str::trim).filter(|s| !s.is_empty()) {
        let separator = if value.contains('\n') { "\n" } else { " " };
        writeln!(out, "{label}:{separator}{value}").unwrap();
    }
}

pub(crate) fn write_filename(out: &mut String, name: &str) {
    out.push_str("- ");
    out.extend(
        name.trim()
            .chars()
            .map(|c| if c.is_control() { ' ' } else { c }),
    );
    out.push('\n');
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lesson_labels_preserve_unrecognized_names() {
        use crate::i18n::Language;
        Language::Ru.sync_scope(|| {
            assert_eq!(lesson_label(" Теоретическое занятие "), "Теория");
            assert_eq!(lesson_label("ПРАКТИЧЕСКОЕ ЗАНЯТИЕ"), "Практика");
            assert_eq!(lesson_label("Дифференцированный зачет"), "Дифф. зачёт");
            assert_eq!(lesson_label("Экзамен по модулю"), "Экзамен по модулю");
        });
        Language::En.sync_scope(|| {
            assert_eq!(lesson_label("Экзамен"), "Exam");
            assert_eq!(lesson_label("Лабораторная работа"), "Lab");
        });
    }

    #[test]
    fn grade_modifiers_and_attendance_are_distinct() {
        crate::i18n::Language::Ru.sync_scope(|| {
            for (grade, mark, expected) in [
                (0, 0, ""),
                (4, 256, "Оценка: 4-\n"),
                (0, 128, "Оценка: +\n"),
                (0, 16, "Отметка: Н\n"),
                (5, 32, "Оценка: 5\nОтметка: О\n"),
            ] {
                let mut text = String::new();
                write_assessment(&mut text, grade, mark);
                assert_eq!(text, expected);
            }
        });
    }

    #[test]
    fn each_attachment_occupies_one_list_item() {
        let mut list = String::new();
        write_filename(&mut list, "Задание.pdf");
        write_filename(&mut list, "Пример\nответа.docx");
        assert_eq!(list, "- Задание.pdf\n- Пример ответа.docx\n");
    }
}

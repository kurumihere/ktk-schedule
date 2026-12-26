//! Render private or shareable lessons from the same timetable and reference data.

use super::time::{write_day_summary, write_gap, write_time};
use super::*;

/// File captions available from the active session.
#[derive(Default)]
pub struct Assets {
    pub documents: HashMap<i64, Document>,
}

/// Strip a curriculum code only when a readable subject name remains.
fn discipline_name(name: &str) -> &str {
    static PREFIX: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(
            r"(?i)^(?:МДК|ПМ|ОПД?|ОУД|ООД|ОД|ОГСЭ|СГ|ЕН|УП|ПП)\.?\s*(?:[0-9]+(?:\.[0-9]+)*\.?)?(?:\s*[-:–—]\s*|\s+|$)",
        ).unwrap()
    });
    let name = name.trim();
    PREFIX
        .find(name)
        .map(|m| name[m.end()..].trim_start())
        .filter(|rest| !rest.is_empty())
        .unwrap_or(name)
}

fn billing_label(code: &str) -> Option<&str> {
    match code {
        "Theoretical" => Some(crate::messages::LESSON_THEORY),
        "Practice" => Some(crate::messages::LESSON_PRACTICE),
        "IndependentWork" => Some(crate::messages::LESSON_INDEPENDENT),
        _ => None,
    }
}

fn lesson_label(name: &str) -> &str {
    let name = name.trim();
    match name.to_lowercase().as_str() {
        "теоретическое занятие" | "теория" => {
            crate::messages::LESSON_THEORY
        }
        "практическое задание" | "практическая работа" | "практическое занятие" | "практика" => {
            crate::messages::LESSON_PRACTICE
        }
        "лабораторная" | "лабораторная работа" | "лабораторное занятие" => {
            "ЛР"
        }
        "лекция" => "Л",
        "экзамен" | "экзамен по модулю" => "Э",
        "зачет" | "зачёт" => "З",
        "дифф. зачёт" | "дифф. зачет" | "дифференцированный зачет" | "дифференцированный зачёт" => {
            "ДЗ"
        }
        "семинар" => "С",
        "консультация" => "К",
        "самостоятельная работа" | "самостоятельная учебная работа" => {
            crate::messages::LESSON_INDEPENDENT
        }
        _ => name,
    }
}

/// Interpret plus and minus marks separately from attendance codes.
fn write_assessment(out: &mut String, grade: i64, mark: i64) {
    let suffix = match mark {
        128 => "+",
        256 => "-",
        _ => "",
    };
    if grade != 0 {
        writeln!(out, "{}: {grade}{suffix}", crate::messages::GRADE).unwrap();
    } else if !suffix.is_empty() {
        writeln!(out, "{}: {suffix}", crate::messages::GRADE).unwrap();
    }
    if mark != 0 && suffix.is_empty() {
        let attendance = match mark {
            16 => "Н".into(),
            32 => "О".into(),
            other => other.to_string(),
        };
        writeln!(out, "Отметка: {attendance}").unwrap();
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

/// Render a private day with the details available to the signed-in user.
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

/// Group visible lessons by slot and insert gaps between occupied slots.
///
/// The audience controls which private details can reach the output.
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
        "{}{label}\n",
        if today {
            format!("{} | ", crate::messages::TODAY)
        } else {
            String::new()
        }
    );
    let mut subjects = visible_subjects(day, view, teacher || is_personal);
    subjects.retain(|s| PAIR_NUMBERS.contains(&s.pair));
    subjects.sort_by_key(|s| s.pair);
    if subjects.is_empty() {
        out.push('\n');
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
    let mut times = refs
        .presets
        .get(&day.call_preset)
        .map(timings)
        .unwrap_or_default();
    let independent = |s: &Subject| {
        s.extended_data.billing_type == "IndependentWork"
            || (s.extended_data.billing_type.is_empty()
                && refs
                    .types
                    .get(&s.extended_data.pair_type)
                    .is_some_and(|t| lesson_label(&t.name) == crate::messages::LESSON_INDEPENDENT))
    };
    // A parallel class can still use the bells for the same pair.
    let mut timed_pairs = Vec::new();
    let mut count = 0;
    for items in subjects.chunk_by(|a, b| a.pair == b.pair) {
        count += 1;
        let pair = items[0].pair;
        if items.iter().all(|s| independent(s)) {
            times.remove(&pair);
        } else {
            timed_pairs.push(pair);
        }
    }
    write_day_summary(&mut out, count, &timed_pairs, &times, today.then_some(now));
    out.push('\n');
    let mut previous = None;
    for items in subjects.chunk_by(|a, b| a.pair == b.pair) {
        let pair = items[0].pair;
        if let Some(prev) = previous
            && pair > prev + 1
        {
            write_gap(&mut out, prev, pair, &times);
        }
        previous = Some(pair);
        for s in items {
            let slot = times.get(&pair).filter(|_| !independent(s));
            write!(out, "{pair} пара").unwrap();
            if let Some((start, end)) = slot {
                write!(out, " [{} {}]", end - start, crate::messages::MINUTE).unwrap();
            }
            if view.show_all
                && let Some(sub) = personal_subgroup(&s.subgroup)
            {
                write!(out, " [{}]", if sub == "left" { 1 } else { 2 }).unwrap();
            }
            write!(out, " | {}", discipline_name(&s.discipline)).unwrap();
            let kind = refs
                .types
                .get(&s.extended_data.pair_type)
                .map(|t| lesson_label(&t.name))
                .filter(|name| !name.is_empty())
                .or_else(|| billing_label(&s.extended_data.billing_type));
            if let Some(kind) = kind {
                write!(out, " [ {kind} ]").unwrap();
            }
            out.push('\n');
            write_time(&mut out, slot);
            if matches!(audience, Audience::Private { teacher: false, .. }) {
                write_assessment(&mut out, s.appraisal, s.mark);
            }
            if !teacher {
                if !s.teacher.is_empty() {
                    writeln!(out, "{}", s.teacher).unwrap();
                }
            } else if !s.group.is_empty() {
                writeln!(out, "Группа: {}", s.group).unwrap();
            }
            if s.extended_data.remote {
                writeln!(out, "{}: Дистанционно", crate::messages::ROOM).unwrap();
            } else if s.lecture_hall > 0 || refs.halls.contains_key(&s.lecture_hall) {
                writeln!(
                    out,
                    "{}: {}",
                    crate::messages::ROOM,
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
                write_detail(&mut out, "Задание", h.task.as_deref());
                if let Some(value) = h
                    .deadline
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    writeln!(
                        out,
                        "Срок сдачи: {}",
                        format_deadline(value, now.timezone())
                    )
                    .unwrap();
                }
            }
            write_detail(&mut out, "Вебинар", h.webinar.as_deref());
            if let Audience::Private { assets, .. } = audience {
                let n = h.files.len();
                if n > 0 {
                    writeln!(out, "{}", crate::messages::file_count(n)).unwrap();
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

/// Keep each filename on one line even if its caption contains control characters.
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
    fn discipline_codes_are_removed_only_before_a_title() {
        assert_eq!(
            discipline_name("УП.01 Учебная практика"),
            "Учебная практика"
        );
        for title in [
            "МДК.01.02 Веб",
            "МДК 01.02. Веб",
            "ОП.03 - Веб",
            "МДК Веб",
            "ПМ.01 Веб",
        ] {
            assert_eq!(discipline_name(title), "Веб");
        }
        for title in [
            "МДК.01.02",
            "Операционные системы",
            "Основы МДК",
            "3D-моделирование",
        ] {
            assert_eq!(discipline_name(title), title);
        }
    }

    #[test]
    fn lesson_labels_preserve_unrecognized_names() {
        assert_eq!(lesson_label(" Теоретическое занятие "), "Т");
        assert_eq!(lesson_label("ПРАКТИЧЕСКОЕ ЗАНЯТИЕ"), "ПЗ");
        assert_eq!(lesson_label("Дифференцированный зачет"), "ДЗ");
        assert_eq!(lesson_label("Экзамен по модулю"), "Э");
        assert_eq!(lesson_label("Проект"), "Проект");
    }

    #[test]
    fn grade_modifiers_and_attendance_are_distinct() {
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
    }

    #[test]
    fn each_attachment_occupies_one_list_item() {
        let mut list = String::new();
        write_filename(&mut list, "Задание.pdf");
        write_filename(&mut list, "Пример\nответа.docx");
        assert_eq!(list, "- Задание.pdf\n- Пример ответа.docx\n");
    }
}

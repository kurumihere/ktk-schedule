//! Bell times, gaps and progress through the current teaching day.

use super::*;

/// Round elapsed seconds to the nearest minute and omit zero hours.
pub fn duration(seconds: i64) -> String {
    let minutes = ((seconds + 30) / 60).max(0);
    let (hour, minute) = (crate::messages::HOUR, crate::messages::MINUTE);
    match (minutes / 60, minutes % 60) {
        (0, m) => format!("{m} {minute}"),
        (h, 0) => format!("{h} {hour}"),
        (h, m) => format!("{h} {hour} {m} {minute}"),
    }
}

/// Display complete days, hours and minutes since the bot started.
pub fn uptime(seconds: u64) -> String {
    let mins = seconds / 60;
    let mut parts = Vec::new();
    if mins >= 1440 {
        parts.push(format!("{}д", mins / 1440));
    }
    if mins >= 60 {
        parts.push(format!("{}{}", mins % 1440 / 60, crate::messages::HOUR));
    }
    parts.push(format!("{}{}", mins % 60, crate::messages::MINUTE));
    parts.join(" ")
}

/// Map one-based slot numbers to start and end minutes after midnight.
///
/// An invalid duration or break makes subsequent times unreliable.
pub fn timings(preset: &Preset) -> HashMap<i64, (i64, i64)> {
    let time = preset
        .begin
        .split_once('T')
        .map(|(_, t)| t)
        .unwrap_or(&preset.begin);
    let mut parts = time.split(':');
    let mut timings = HashMap::new();
    let mut component = || parts.next()?.parse::<u8>().ok();
    let (Some(hour @ 0..=23), Some(minute @ 0..=59)) = (component(), component()) else {
        return timings;
    };
    let mut start = i64::from(hour) * 60 + i64::from(minute);
    for (i, call) in preset.call_set.iter().enumerate() {
        // Later slots depend on every preceding duration and break.
        if call.duration <= 0 || call.duration > 24 * 60 - start {
            break;
        }
        let end = start + call.duration;
        timings.insert(i as i64 + 1, (start, end));
        if !(0..=24 * 60 - end).contains(&call.r#break) {
            break;
        }
        start = end + call.r#break;
    }
    timings
}

fn write_interval(out: &mut String, start: i64, end: i64) {
    write!(
        out,
        "{:02}:{:02} - {:02}:{:02}",
        start / 60,
        start % 60,
        end / 60,
        end % 60
    )
    .unwrap();
}

/// Describe consecutive empty slots between lessons with known slot numbers.
pub(super) fn write_gap(
    out: &mut String,
    previous: i64,
    next: i64,
    times: &HashMap<i64, (i64, i64)>,
) {
    let first = previous + 1;
    let last = next - 1;
    let label = if first == last {
        format!("Окно | {pair} пара", pair = first)
    } else {
        format!("Окно | пары {first} - {last}")
    };
    writeln!(out, "{label}").unwrap();
    if let (Some(&(_, start)), Some(&(end, _))) = (times.get(&previous), times.get(&next))
        && start < end
    {
        write_interval(out, start, end);
        writeln!(out, " | {}", duration((end - start) * 60)).unwrap();
    }
    out.push('\n');
}

pub(super) fn write_time(out: &mut String, time: Option<&(i64, i64)>) {
    if let Some(&(start, end)) = time {
        write_interval(out, start, end);
        out.push('\n');
    }
}

/// Count parallel lessons once per slot and show progress when the day is current.
pub(super) fn write_day_summary(
    out: &mut String,
    subjects: &[&Subject],
    times: &HashMap<i64, (i64, i64)>,
    now: Option<DateTime<Tz>>,
) {
    let (Some(first), Some(last)) = (subjects.first(), subjects.last()) else {
        return;
    };
    let mut pairs = subjects
        .chunk_by(|a, b| a.pair == b.pair)
        .map(|items| items[0].pair);
    out.push_str(&crate::messages::pair_count(pairs.clone().count()));
    let (Some(&(start, _)), Some(&(_, end))) = (times.get(&first.pair), times.get(&last.pair))
    else {
        out.push('\n');
        return;
    };
    out.push_str(" | ");
    write_interval(out, start, end);
    out.push('\n');
    let Some(now) = now else { return };
    let minute = i64::from(now.num_seconds_from_midnight()) / 60;
    while let Some(pair) = pairs.next() {
        let Some(&(start, end)) = times.get(&pair) else {
            return;
        };
        if minute >= end {
            continue;
        }
        if minute < start {
            writeln!(
                out,
                "{pair}-я пара начнётся через {}",
                duration((start - minute) * 60)
            )
            .unwrap();
        } else {
            writeln!(
                out,
                "Идёт {pair}-я пара, осталось {}",
                duration((end - minute) * 60)
            )
            .unwrap();
            if let Some(&(next, _)) = pairs.next().and_then(|n| times.get(&n)) {
                let time = format!("{:02}:{:02}", next / 60, next % 60);
                writeln!(out, "Следующая пара в {time}").unwrap();
            }
        }
        return;
    }
    writeln!(out, "Занятия закончились").unwrap();
}

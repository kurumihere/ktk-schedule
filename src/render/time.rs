use super::*;

pub fn duration(seconds: i64) -> String {
    let minutes = ((seconds + 30) / 60).max(0);
    let (hour, minute) = (tr!(HOUR), tr!(MINUTE));
    match (minutes / 60, minutes % 60) {
        (0, m) => format!("{m} {minute}"),
        (h, 0) => format!("{h} {hour}"),
        (h, m) => format!("{h} {hour} {m} {minute}"),
    }
}

pub fn uptime(seconds: u64) -> String {
    let mins = seconds / 60;
    let mut parts = Vec::new();
    if mins >= 1440 {
        parts.push(format!("{}{}", mins / 1440, tr!(DAY)));
    }
    if mins >= 60 {
        parts.push(format!("{}{}", mins % 1440 / 60, tr!(HOUR)));
    }
    parts.push(format!("{}{}", mins % 60, tr!(MINUTE)));
    parts.join(" ")
}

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

pub(super) fn write_time(
    out: &mut String,
    time: Option<&(i64, i64)>,
    kind: Option<&str>,
    today: bool,
    now: DateTime<Tz>,
) {
    let Some(&(start, end)) = time else {
        if let Some(kind) = kind {
            writeln!(out, "{kind}").unwrap();
        }
        return;
    };
    write!(
        out,
        "{:02}:{:02} - {:02}:{:02}",
        start / 60,
        start % 60,
        end / 60,
        end % 60
    )
    .unwrap();
    if let Some(kind) = kind {
        write!(out, " | {kind}").unwrap();
    }
    out.push('\n');
    if today {
        let seconds = i64::from(now.num_seconds_from_midnight());
        if seconds >= start * 60 && seconds < end * 60 {
            writeln!(
                out,
                "{}",
                tr!(
                    IN_PROGRESS,
                    elapsed = duration(seconds - start * 60),
                    remaining = duration(end * 60 - seconds)
                )
            )
            .unwrap();
        } else if seconds < start * 60 && start * 60 - seconds <= 3600 {
            writeln!(
                out,
                "{}",
                tr!(STARTS_IN, time = duration(start * 60 - seconds))
            )
            .unwrap();
        }
    }
}

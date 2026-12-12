use super::*;

pub fn parse_schedule(value: &Value) -> Result<Vec<ScheduleDay>> {
    if value.is_object()
        && let Ok((days, _)) = parse_digital_schedule(value)
    {
        return Ok(days);
    }
    let Some(items) = value.as_array() else {
        bail!("schedule response is not an array")
    };
    if items.is_empty() {
        return Ok(Vec::new());
    }
    if items[0].get("Date").is_some() {
        let mut days = Vec::with_capacity(items.len());
        for raw in items {
            match lenient_day(raw) {
                Some(day) => days.push(day),
                None => tracing::warn!("skipping schedule day without a usable date"),
            }
        }
        ensure!(!days.is_empty(), "schedule contains no usable days");
        return Ok(days);
    }
    let wrapper = &items[0];
    let list = wrapper["DayList"]
        .as_array()
        .ok_or_else(|| anyhow::anyhow!("schedule has neither Date nor DayList"))?;
    let mut days = Vec::with_capacity(list.len());
    for d in list {
        let date = d["Date"].as_str().unwrap_or_default();
        if date.is_empty() {
            tracing::warn!("skipping schedule day without a usable date");
            continue;
        }
        let mut day = ScheduleDay {
            date: date.into(),
            ..Default::default()
        };
        if let Some(pairs) = d["Pairs"].as_array() {
            for pair in pairs {
                if let Some(groups) = pair["Subgroups"].as_object() {
                    for (group, subjects) in groups {
                        if let Some(subjects) = subjects.as_array() {
                            for subject in subjects {
                                match serde_json::from_value::<Subject>(subject.clone()) {
                                    Ok(mut subject) => {
                                        subject.pair = pair["Number"].as_i64().unwrap_or(0);
                                        subject.subgroup = group.clone();
                                        if day.call_preset == 0 {
                                            day.call_preset = subject.call_preset;
                                        }
                                        day.subjects.push(subject);
                                    }
                                    Err(error) => {
                                        tracing::warn!(
                                            %error,
                                            "skipping malformed subject"
                                        );
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        days.push(day);
    }
    ensure!(!days.is_empty(), "schedule contains no usable days");
    Ok(days)
}

/// Parse one `Date`-shaped day, skipping malformed lessons instead of
/// failing the whole week when the site changes a field.
fn lenient_day(raw: &Value) -> Option<ScheduleDay> {
    let date = raw.get("Date").and_then(Value::as_str).unwrap_or_default();
    if date.is_empty() {
        return None;
    }
    let mut day = ScheduleDay {
        call_preset: raw.get("CallPreset").and_then(Value::as_i64).unwrap_or(0),
        date: date.into(),
        subjects: Vec::new(),
    };
    if let Some(subjects) = raw.get("Subjects").and_then(Value::as_array) {
        for subject in subjects {
            match serde_json::from_value::<Subject>(subject.clone()) {
                Ok(subject) => day.subjects.push(subject),
                Err(error) => tracing::warn!(%error, "skipping malformed subject"),
            }
        }
    }
    Some(day)
}

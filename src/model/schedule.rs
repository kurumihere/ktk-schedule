use super::*;

/// Parse a digital week from the raw server response (seroval) or already decoded JSON.
pub fn parse_digital_schedule(value: &Value) -> Result<(Vec<ScheduleDay>, ReferenceData)> {
    if value.get("t").is_some() || value.get("result").is_some() {
        digital_week(&decode_seroval(value)?)
    } else {
        digital_week(value)
    }
}

fn pair_type_id(value: &Value) -> Option<i64> {
    value
        .as_i64()
        .or_else(|| value.as_str()?.trim().parse().ok())
}

/// Parse a decoded digital week: lessons plus the halls, pair types and bell presets it uses.
pub fn digital_week(root: &Value) -> Result<(Vec<ScheduleDay>, ReferenceData)> {
    let days_raw = root
        .get("days")
        .and_then(Value::as_array)
        .ok_or_else(|| anyhow::anyhow!("digital schedule missing days array"))?;

    let refs_obj = root.get("references");
    let mut teachers = HashMap::new();
    if let Some(t_list) = refs_obj
        .and_then(|r| r.get("teachers"))
        .and_then(Value::as_array)
    {
        for t in t_list {
            if let Some(id) = t.get("id").and_then(Value::as_str) {
                let s = t.get("surname").and_then(Value::as_str).unwrap_or_default();
                let n = t.get("name").and_then(Value::as_str).unwrap_or_default();
                let p = t
                    .get("patronymic")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                let full = format!("{s} {n} {p}").trim().to_string();
                teachers.insert(id.to_string(), full);
            }
        }
    }

    let mut halls = HashMap::new();
    let mut remote_halls = HashSet::new();
    if let Some(a_list) = refs_obj
        .and_then(|r| r.get("auditoriums"))
        .and_then(Value::as_array)
    {
        for a in a_list {
            if let Some(id) = a.get("auditoriumId").and_then(Value::as_i64) {
                let code = a
                    .get("code")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .trim()
                    .to_string();
                let b_code = a
                    .get("buildingShortCode")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .trim();
                let is_virtual =
                    a.get("variant").and_then(Value::as_str) == Some("virtual") || code == "Д";
                if is_virtual {
                    remote_halls.insert(id);
                }
                let (number, building) = if is_virtual {
                    ("Дистанционно".to_string(), String::new())
                } else {
                    (code, b_code.to_string())
                };
                halls.insert(
                    id,
                    Hall {
                        id,
                        number,
                        building,
                    },
                );
            }
        }
    }

    let mut types = HashMap::new();
    let mut billing_types = HashMap::new();
    if let Some(pt_list) = refs_obj
        .and_then(|r| r.get("pairTypes"))
        .and_then(Value::as_array)
    {
        for pt in pt_list {
            if let Some(id) = pt.get("id").and_then(pair_type_id) {
                let name = pt
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                if let Some(code) = pt.get("billingType").and_then(Value::as_str) {
                    billing_types.insert(id, code);
                }
                if !name.trim().is_empty() {
                    types.insert(id, PairType { id, name });
                }
            }
        }
    }

    let mut presets = HashMap::new();
    if let Some(cp_list) = root.get("callPresets").and_then(Value::as_array) {
        for cp in cp_list {
            if let Some(id) = cp.get("id").and_then(Value::as_i64) {
                let begin = cp
                    .get("beginTime")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                let mut call_set = Vec::new();
                if let Some(steps) = cp.get("steps").and_then(Value::as_array) {
                    for step in steps {
                        let pair_number = step
                            .get("position")
                            .and_then(Value::as_i64)
                            .filter(|&pos| pos >= 0)
                            .and_then(|pos| pos.checked_add(1))
                            .unwrap_or_else(|| call_set.len() as i64 + 1);
                        let duration = step.get("duration").and_then(Value::as_i64).unwrap_or(0);
                        let break_duration = step
                            .get("breakDuration")
                            .and_then(Value::as_i64)
                            .unwrap_or(0);
                        call_set.push(Call {
                            duration,
                            r#break: break_duration,
                            pair_number,
                        });
                    }
                }
                presets.insert(
                    id,
                    Preset {
                        id,
                        begin,
                        call_set,
                    },
                );
            }
        }
    }

    let mut bell_assignments = HashMap::new();
    if let Some(scopes) = root.get("bellScopes").and_then(Value::as_array) {
        for scope in scopes {
            if let Some(assignments) = scope.get("assignments").and_then(Value::as_array) {
                for a in assignments {
                    if let (Some(date), Some(preset_id)) = (
                        a.get("date").and_then(Value::as_str),
                        a.get("presetId").and_then(Value::as_i64),
                    ) {
                        bell_assignments.insert(date.to_string(), preset_id);
                    }
                }
            }
        }
    }

    let mut schedule_days = Vec::with_capacity(days_raw.len());
    for d in days_raw {
        let date = d.get("date").and_then(Value::as_str).unwrap_or_default();
        if date.is_empty() {
            continue;
        }
        let call_preset = bell_assignments.get(date).copied().unwrap_or(0);
        let mut day = ScheduleDay {
            call_preset,
            date: date.to_string(),
            subjects: Vec::new(),
        };
        let parse_lesson =
            |pair_number: i64, lesson: &serde_json::Map<String, Value>| -> Option<Subject> {
                let discipline = ["disciplineShortName", "disciplineFullName"]
                    .into_iter()
                    .filter_map(|field| lesson.get(field).and_then(Value::as_str))
                    .map(str::trim)
                    .find(|name| !name.is_empty())?
                    .to_owned();
                let auditorium_id = lesson
                    .get("auditoriumId")
                    .and_then(Value::as_i64)
                    .unwrap_or(0);
                let teacher_name = lesson
                    .get("teacherId")
                    .and_then(Value::as_str)
                    .and_then(|id| teachers.get(id))
                    .cloned()
                    .unwrap_or_default();
                let group = lesson
                    .get("groupId")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                let subgroup = lesson
                    .get("subgroup")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                let pair_type = lesson.get("pairTypeId").and_then(pair_type_id).unwrap_or(0);
                let sheet = lesson.get("journalId").and_then(Value::as_i64).unwrap_or(0);
                let appraisal = lesson
                    .get("assessment")
                    .and_then(|a| a.get("grade"))
                    .and_then(Value::as_i64)
                    .unwrap_or(0);
                let mark = lesson
                    .get("assessment")
                    .and_then(|a| a.get("mark"))
                    .and_then(Value::as_i64)
                    .unwrap_or(0);

                Some(Subject {
                    pair: pair_number,
                    discipline,
                    lecture_hall: auditorium_id,
                    teacher: teacher_name,
                    group,
                    subgroup,
                    appraisal,
                    mark,
                    extended_data: ExtendedData {
                        pair_type,
                        billing_type: lesson
                            .get("billingType")
                            .and_then(Value::as_str)
                            .filter(|code| !code.is_empty())
                            .or_else(|| billing_types.get(&pair_type).copied())
                            .unwrap_or_default()
                            .to_owned(),
                        remote: remote_halls.contains(&auditorium_id),
                        has_homework: lesson
                            .get("hasHomework")
                            .and_then(Value::as_bool)
                            .unwrap_or(false),
                    },
                    extra_data: ExtraData {
                        sheet,
                        homework: Homework::default(),
                    },
                })
            };

        if let Some(pages) = d.get("pages").and_then(Value::as_array) {
            for page in pages {
                if let Some(pairs) = page.get("pairs").and_then(Value::as_array) {
                    for p in pairs {
                        let pair_number = p.get("pairNumber").and_then(Value::as_i64).unwrap_or(0);
                        if let Some(lesson) = p.get("lesson").and_then(Value::as_object)
                            && let Some(s) = parse_lesson(pair_number, lesson)
                        {
                            day.subjects.push(s);
                        }
                    }
                }
            }
        }
        if let Some(pairs) = d.get("pairs").and_then(Value::as_array) {
            for p in pairs {
                let pair_number = p.get("pairNumber").and_then(Value::as_i64).unwrap_or(0);
                if let Some(ordinary) = p.get("ordinary").and_then(Value::as_object) {
                    for list_key in ["wholeLessons", "leftLessons", "rightLessons"] {
                        if let Some(lessons) = ordinary.get(list_key).and_then(Value::as_array) {
                            for l in lessons {
                                if let Some(lesson) = l.as_object()
                                    && let Some(mut s) = parse_lesson(pair_number, lesson)
                                {
                                    if s.subgroup.is_empty() {
                                        s.subgroup = match list_key {
                                            "leftLessons" => "left",
                                            "rightLessons" => "right",
                                            _ => "middle",
                                        }
                                        .into();
                                    }
                                    day.subjects.push(s);
                                }
                            }
                        }
                    }
                }
                if let Some(dirs) = p.get("directions").and_then(Value::as_array) {
                    for dir in dirs {
                        if let Some(lessons) = dir.get("lessons").and_then(Value::as_array) {
                            for l in lessons {
                                if let Some(lesson) = l.as_object()
                                    && let Some(s) = parse_lesson(pair_number, lesson)
                                {
                                    day.subjects.push(s);
                                }
                            }
                        }
                    }
                }
            }
        }
        day.subjects.sort_by_key(|s| s.pair);
        schedule_days.push(day);
    }
    ensure!(
        days_raw.is_empty() || !schedule_days.is_empty(),
        "digital schedule contains no usable days"
    );
    let ref_data = ReferenceData {
        halls,
        presets,
        types,
    };
    Ok((schedule_days, ref_data))
}

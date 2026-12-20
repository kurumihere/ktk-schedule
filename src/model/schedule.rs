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

#[derive(Deserialize)]
struct Teacher<'a> {
    id: &'a str,
    surname: Option<&'a str>,
    name: Option<&'a str>,
    patronymic: Option<&'a str>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Auditorium<'a> {
    auditorium_id: i64,
    code: Option<&'a str>,
    building_short_code: Option<&'a str>,
    variant: Option<&'a str>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LessonType<'a> {
    #[serde(deserialize_with = "type_id")]
    id: i64,
    name: Option<&'a str>,
    billing_type: Option<&'a str>,
}

fn type_id<'de, D: Deserializer<'de>>(data: D) -> Result<i64, D::Error> {
    pair_type_id(&Value::deserialize(data)?)
        .ok_or_else(|| serde::de::Error::custom("invalid pair type id"))
}

// One malformed reference must not hide the rest of the timetable.
fn records<'a, T: Deserialize<'a>>(value: &'a Value) -> impl Iterator<Item = T> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|row| T::deserialize(row).ok())
}

#[derive(Deserialize)]
struct Day<'a> {
    date: Option<&'a str>,
    pages: Option<Vec<Page>>,
    pairs: Option<Vec<GroupPair>>,
}

#[derive(Deserialize)]
struct Page {
    pairs: Option<Vec<PersonalPair>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PersonalPair {
    pair_number: i64,
    lesson: Option<Lesson>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GroupPair {
    pair_number: i64,
    ordinary: Option<Ordinary>,
    directions: Option<Vec<Direction>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Ordinary {
    whole_lessons: Option<Vec<Lesson>>,
    left_lessons: Option<Vec<Lesson>>,
    right_lessons: Option<Vec<Lesson>>,
}

#[derive(Deserialize)]
struct Direction {
    lessons: Option<Vec<Lesson>>,
}

#[derive(Deserialize, Default)]
struct Assessment {
    grade: Option<i64>,
    mark: Option<i64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Lesson {
    discipline_short_name: Option<String>,
    discipline_full_name: Option<String>,
    teacher_id: Option<String>,
    group_id: Option<String>,
    subgroup: Option<String>,
    auditorium_id: Option<i64>,
    journal_id: Option<i64>,
    #[serde(default, deserialize_with = "optional_type_id")]
    pair_type_id: i64,
    billing_type: Option<String>,
    has_homework: Option<bool>,
    assessment: Option<Assessment>,
}

fn optional_type_id<'de, D: Deserializer<'de>>(data: D) -> Result<i64, D::Error> {
    Ok(pair_type_id(&Value::deserialize(data)?).unwrap_or_default())
}

impl Day<'_> {
    // Personal weeks use pages. Group weeks split pairs by subgroup and direction.
    fn visit_lessons(self, mut add: impl FnMut(i64, Lesson, &str)) {
        for page in self.pages.unwrap_or_default() {
            for pair in page.pairs.unwrap_or_default() {
                if let Some(lesson) = pair.lesson {
                    add(pair.pair_number, lesson, "");
                }
            }
        }
        for pair in self.pairs.unwrap_or_default() {
            if let Some(ordinary) = pair.ordinary {
                for (lessons, subgroup) in [
                    (ordinary.whole_lessons, "middle"),
                    (ordinary.left_lessons, "left"),
                    (ordinary.right_lessons, "right"),
                ] {
                    for lesson in lessons.unwrap_or_default() {
                        add(pair.pair_number, lesson, subgroup);
                    }
                }
            }
            for direction in pair.directions.unwrap_or_default() {
                for lesson in direction.lessons.unwrap_or_default() {
                    add(pair.pair_number, lesson, "");
                }
            }
        }
    }
}

/// Parse a decoded digital week: lessons plus the halls, pair types and bell presets it uses.
pub fn digital_week(root: &Value) -> Result<(Vec<ScheduleDay>, ReferenceData)> {
    let days_raw = root
        .get("days")
        .and_then(Value::as_array)
        .ok_or_else(|| anyhow::anyhow!("digital schedule missing days array"))?;

    let refs = &root["references"];
    let mut teachers = HashMap::new();
    for teacher in records::<Teacher>(&refs["teachers"]) {
        let surname = teacher.surname.unwrap_or_default();
        let name = teacher.name.unwrap_or_default();
        let patronymic = teacher.patronymic.unwrap_or_default();
        let full = format!("{surname} {name} {patronymic}");
        teachers.insert(teacher.id, full.trim().to_owned());
    }

    let mut halls = HashMap::new();
    let mut remote_halls = HashSet::new();
    for room in records::<Auditorium>(&refs["auditoriums"]) {
        let id = room.auditorium_id;
        let code = room.code.unwrap_or_default().trim();
        let (number, building) = if room.variant == Some("virtual") || code == "Д" {
            remote_halls.insert(id);
            ("Дистанционно", "")
        } else {
            (code, room.building_short_code.unwrap_or_default().trim())
        };
        halls.insert(
            id,
            Hall {
                id,
                number: number.into(),
                building: building.into(),
            },
        );
    }

    let mut types = HashMap::new();
    let mut billing_types = HashMap::new();
    let catalog = &refs["pairTypes"];
    // The site returns either a versioned catalog or a plain list.
    let items = catalog.pointer("/records/items").unwrap_or(catalog);
    for kind in records::<LessonType>(items) {
        let id = kind.id;
        if let Some(code) = kind.billing_type {
            billing_types.insert(id, code);
        }
        if let Some(name) = kind.name.filter(|name| !name.trim().is_empty()) {
            types.insert(
                id,
                PairType {
                    id,
                    name: name.into(),
                },
            );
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
    for raw in days_raw {
        let source = Day::deserialize(raw).map_err(|_| anyhow::anyhow!("invalid timetable day"))?;
        let Some(date) = source.date.filter(|date| !date.is_empty()) else {
            continue;
        };
        let mut day = ScheduleDay {
            call_preset: bell_assignments.get(date).copied().unwrap_or_default(),
            date: date.into(),
            subjects: Vec::new(),
        };
        source.visit_lessons(|pair, lesson, fallback| {
            let Some(discipline) = [
                lesson.discipline_short_name.as_deref(),
                lesson.discipline_full_name.as_deref(),
            ]
            .into_iter()
            .flatten()
            .map(str::trim)
            .find(|name| !name.is_empty()) else {
                return;
            };
            let hall = lesson.auditorium_id.unwrap_or_default();
            let pair_type = lesson.pair_type_id;
            let assessment = lesson.assessment.unwrap_or_default();
            day.subjects.push(Subject {
                pair,
                discipline: discipline.into(),
                lecture_hall: hall,
                teacher: lesson
                    .teacher_id
                    .as_deref()
                    .and_then(|id| teachers.get(id))
                    .cloned()
                    .unwrap_or_default(),
                group: lesson.group_id.unwrap_or_default(),
                subgroup: lesson
                    .subgroup
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| fallback.into()),
                appraisal: assessment.grade.unwrap_or_default(),
                mark: assessment.mark.unwrap_or_default(),
                extended_data: ExtendedData {
                    pair_type,
                    billing_type: lesson
                        .billing_type
                        .as_deref()
                        .filter(|s| !s.is_empty())
                        .or_else(|| billing_types.get(&pair_type).copied())
                        .unwrap_or_default()
                        .into(),
                    remote: remote_halls.contains(&hall),
                    has_homework: lesson.has_homework.unwrap_or_default(),
                },
                extra_data: ExtraData {
                    sheet: lesson.journal_id.unwrap_or_default(),
                    homework: Homework::default(),
                },
            });
        });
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

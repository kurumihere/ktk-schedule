use super::*;

impl Workspace {
    pub async fn schedule(&self, group: i64, week: Week, scope: &str) -> Result<Vec<ScheduleDay>> {
        let week_start = week.start.format("%Y-%m-%d").to_string();
        let result = if scope.starts_with("group:") {
            let group = group.to_string();
            self.call(
                ServerFn::Group,
                &[("groupId", &group), ("weekStart", &week_start)],
            )
            .await?
        } else {
            let function = if scope.starts_with("teacher:") || !self.teacher.is_empty() {
                ServerFn::Teacher
            } else {
                ServerFn::Student
            };
            self.call(function, &[("weekStart", &week_start)]).await?
        };
        if let Some(error) = server_error(&result) {
            return Err(error);
        }
        let (mut days, refs) = digital_week(&result)?;
        self.absorb_references(refs).await;
        // Tasks and webinars are separate per lesson; a teacher's week has its own calls.
        if !scope.starts_with("teacher:") && self.teacher.is_empty() {
            let group = scope.starts_with("group:").then(|| group.to_string());
            self.lesson_extras(&mut days, group.as_deref(), &week_start)
                .await;
        }
        Ok(days)
    }

    /// Fill in the task (text, deadline, files) of lessons flagged `hasHomework` and the
    /// webinar of distance lessons. Extras are best effort: the week stands without them.
    async fn lesson_extras(&self, days: &mut [ScheduleDay], group: Option<&str>, week_start: &str) {
        let wanted: Vec<_> = days
            .iter()
            .enumerate()
            .flat_map(|(d, day)| {
                day.subjects.iter().enumerate().filter_map(move |(i, s)| {
                    let (homework, webinar) =
                        (s.extended_data.has_homework, s.extended_data.remote);
                    (s.extra_data.sheet > 0 && (homework || webinar)).then_some((
                        d,
                        i,
                        s.extra_data.sheet,
                        homework,
                        webinar,
                    ))
                })
            })
            .take(MAX_LESSON_EXTRAS / 2)
            .collect();
        let results = stream::iter(wanted.into_iter().map(|(d, i, journal, homework, webinar)| async move {
            let (task, link) = tokio::join!(
                async {
                    if !homework {
                        return None;
                    }
                    self.lesson_homework(journal, group, week_start)
                        .await
                        .inspect_err(|e| tracing::debug!(journal, error = %e, "lesson task unavailable"))
                        .ok()
                        .flatten()
                },
                async {
                    if !webinar {
                        return None;
                    }
                    self.lesson_webinar(journal, group, week_start)
                        .await
                        .inspect_err(|e| tracing::debug!(journal, error = %e, "lesson webinar unavailable"))
                        .ok()
                        .flatten()
                }
            );
            (d, i, task, link)
        }))
        .buffered(4)
        .collect::<Vec<_>>()
        .await;
        for (d, i, task, link) in results {
            let homework = &mut days[d].subjects[i].extra_data.homework;
            if let Some(task) = task {
                *homework = task;
            }
            if link.is_some() {
                homework.webinar = link;
            }
        }
    }

    async fn lesson_call(
        &self,
        student: ServerFn,
        of_group: ServerFn,
        journal: i64,
        group: Option<&str>,
        week_start: &str,
    ) -> Result<Value> {
        let value = match group {
            Some(group) => {
                self.call_fields(
                    of_group,
                    &[
                        ("groupId", Field::Text(group)),
                        ("weekStart", Field::Text(week_start)),
                        ("journalId", Field::Number(journal)),
                    ],
                )
                .await?
            }
            None => {
                self.call_fields(
                    student,
                    &[
                        ("weekStart", Field::Text(week_start)),
                        ("journalId", Field::Number(journal)),
                    ],
                )
                .await?
            }
        };
        if let Some(error) = server_error(&value) {
            return Err(error);
        }
        Ok(value)
    }

    /// `{homework: {task, deadline, files: [{userFileId, caption, ...}]} | null}`; the group
    /// variant may add `status`, and `restricted` gives `None` like a missing task.
    async fn lesson_homework(
        &self,
        journal: i64,
        group: Option<&str>,
        week_start: &str,
    ) -> Result<Option<Homework>> {
        let value = self
            .lesson_call(
                ServerFn::StudentHomework,
                ServerFn::GroupHomework,
                journal,
                group,
                week_start,
            )
            .await?;
        let homework = &value["homework"];
        if restricted(&value) || !homework.is_object() {
            return Ok(None);
        }
        let text = |key: &str| {
            homework[key]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(Into::into)
        };
        let mut files = Vec::new();
        let mut known = self
            .digital_files
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        for file in homework["files"].as_array().into_iter().flatten() {
            let Some(id) = positive_id(&file["userFileId"]) else {
                continue;
            };
            if file["availability"] != "available" || files.len() >= MAX_ATTACHMENTS {
                continue;
            }
            if known.len() >= MAX_DIGITAL_FILES {
                known.clear();
            }
            known.insert(
                id,
                DigitalFile {
                    caption: file["caption"].as_str().unwrap_or_default().trim().into(),
                    extension: file["extension"].as_str().unwrap_or_default().trim().into(),
                    journal,
                    week_start: week_start.into(),
                    group: group.map(Into::into),
                },
            );
            files.push(id);
        }
        Ok(Some(Homework {
            task: text("task"),
            deadline: text("deadline"),
            webinar: None,
            files,
        }))
    }

    /// `{webinar: "https://..." | null}` (the group variant may add `status`).
    async fn lesson_webinar(
        &self,
        journal: i64,
        group: Option<&str>,
        week_start: &str,
    ) -> Result<Option<String>> {
        let value = self
            .lesson_call(
                ServerFn::StudentWebinar,
                ServerFn::GroupWebinar,
                journal,
                group,
                week_start,
            )
            .await?;
        Ok((!restricted(&value))
            .then(|| value["webinar"].as_str().map(str::trim))
            .flatten()
            .filter(|s| !s.is_empty())
            .map(Into::into))
    }

    /// Reference data for rendering, accumulated in memory from digital weeks.
    pub async fn references(&self) -> Arc<ReferenceData> {
        self.digital_refs.read().await.clone()
    }

    /// Start a session with the last persisted references, so cached weeks keep their
    /// hall names and lesson times even before this session fetched anything.
    pub async fn seed_references(&self, refs: ReferenceData) {
        self.absorb_references(refs).await;
    }

    async fn absorb_references(&self, refs: ReferenceData) {
        let mut current = self.digital_refs.write().await;
        let mut merged = ReferenceData::clone(&current);
        if merged.merge(refs) {
            *current = Arc::new(merged);
        }
    }
}
/// Lesson extras answer without `status` for the own timetable (HAR of 2026-11-03); a
/// `status` other than `available` withholds the content.
fn restricted(value: &Value) -> bool {
    value
        .get("status")
        .is_some_and(|status| status != "available")
}

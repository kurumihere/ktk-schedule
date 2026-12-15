use super::*;

impl Workspace {
    pub async fn schedule(&self, group: i64, week: Week, scope: &str) -> Result<Vec<ScheduleDay>> {
        let mut days = self.timetable(group, week, scope).await?;
        if !scope.starts_with("teacher:") && self.teacher.is_empty() {
            let group = scope.starts_with("group:").then(|| group.to_string());
            self.lesson_extras(&mut days, group.as_deref(), &week.start.to_string())
                .await;
        }
        Ok(days)
    }

    pub(crate) async fn timetable(
        &self,
        group: i64,
        week: Week,
        scope: &str,
    ) -> Result<Vec<ScheduleDay>> {
        let week_start = week.start.to_string();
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
        let (days, refs) = digital_week(&result)?;
        self.absorb_references(refs).await;
        Ok(days)
    }

    /// Load optional assignments and webinars independently of the timetable.
    async fn lesson_extras(&self, days: &mut [ScheduleDay], group: Option<&str>, week_start: &str) {
        // A journal can appear in several slots. Each endpoint counts once per journal.
        let mut wanted = HashMap::new();
        let mut remaining = MAX_LESSON_EXTRAS;
        for subject in days.iter().flat_map(|day| &day.subjects) {
            let journal = subject.extra_data.sheet;
            let info = &subject.extended_data;
            if journal <= 0 || !(info.has_homework || info.remote) {
                continue;
            }
            let (homework, webinar) = wanted.entry(journal).or_insert((false, false));
            if info.has_homework && !*homework {
                *homework = true;
                remaining -= 1;
            }
            if remaining > 0 && info.remote && !*webinar {
                *webinar = true;
                remaining -= 1;
            }
            if remaining == 0 {
                break;
            }
        }
        let results = stream::iter(wanted.into_iter().map(|(journal, (homework, webinar))| async move {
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
            (journal, (task, link))
        }))
        .buffer_unordered(4)
        .collect::<HashMap<_, _>>()
        .await;
        for subject in days.iter_mut().flat_map(|day| &mut day.subjects) {
            let Some((task, link)) = results.get(&subject.extra_data.sheet) else {
                continue;
            };
            let homework = &mut subject.extra_data.homework;
            if subject.extended_data.has_homework
                && let Some(task) = task
            {
                homework.clone_from(task);
            }
            if subject.extended_data.remote {
                homework.webinar.clone_from(link);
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

    /// Restricted and missing assignments both return `None`.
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
            if file["availability"] != "available"
                || files.len() >= MAX_ATTACHMENTS
                || files.contains(&id)
            {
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

    pub async fn references(&self) -> Arc<ReferenceData> {
        self.digital_refs.read().await.clone()
    }

    /// Restore references for offline rendering.
    pub async fn seed_references(&self, refs: ReferenceData) {
        self.absorb_references(refs).await;
    }

    async fn absorb_references(&self, refs: ReferenceData) {
        let mut current = self.digital_refs.write().await;
        if refs.is_empty() || current.contains(&refs) {
            return;
        }
        Arc::make_mut(&mut current).merge(refs);
    }
}
/// Personal lesson responses may omit `status`.
fn restricted(value: &Value) -> bool {
    value
        .get("status")
        .is_some_and(|status| status != "available")
}

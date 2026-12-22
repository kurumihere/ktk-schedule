//! Load weekly lessons and enrich visible entries with separately requested details.

use super::*;

#[derive(Clone, Copy, Hash, Eq, PartialEq)]
enum Extra {
    Homework(i64),
    Webinar(i64),
}

/// One shared week with a record of successful detail requests and pending offline writes.
#[derive(Default)]
pub(crate) struct CachedWeek {
    pub days: Arc<Vec<ScheduleDay>>,
    fetched: HashSet<Extra>,
    pub dirty: bool,
}

impl CachedWeek {
    fn missing_homework(&self, subject: &Subject) -> bool {
        let id = subject.extra_data.sheet;
        id > 0 && subject.extended_data.has_homework && !self.fetched.contains(&Extra::Homework(id))
    }

    /// Check whether a previous snapshot could supply an assignment still missing locally.
    pub fn needs_saved_homework(&self) -> bool {
        self.days
            .iter()
            .flat_map(|day| &day.subjects)
            .any(|s| self.missing_homework(s))
    }

    /// Preserve saved assignments only in the offline copy, keeping the current webinar link.
    pub fn offline_snapshot(&self, previous: Vec<ScheduleDay>) -> Arc<Vec<ScheduleDay>> {
        let mut days = self.days.clone();
        for (i, day) in self.days.iter().enumerate() {
            let Some(saved) = previous.iter().find(|old| old.date == day.date) else {
                continue;
            };
            for (j, subject) in day.subjects.iter().enumerate() {
                if !self.missing_homework(subject) {
                    continue;
                }
                let id = subject.extra_data.sheet;
                if let Some(old) = saved.subjects.iter().find(|s| s.extra_data.sheet == id) {
                    let task = &mut Arc::make_mut(&mut days)[i].subjects[j].extra_data.homework;
                    let webinar = task.webinar.take();
                    task.clone_from(&old.extra_data.homework);
                    task.webinar = webinar;
                }
            }
        }
        days
    }

    /// Mark a non-empty response for persistence on the first render.
    pub fn new(days: Vec<ScheduleDay>) -> Self {
        Self {
            dirty: !days.is_empty(),
            days: Arc::new(days),
            ..Self::default()
        }
    }
}

impl Workspace {
    /// Select the personal endpoint for the authenticated role.
    pub(crate) fn personal_scope(&self) -> ScheduleScope {
        if self.teacher.is_empty() {
            ScheduleScope::Student
        } else {
            ScheduleScope::Teacher
        }
    }

    /// Fetch a week and request available details for all of its lessons.
    pub async fn schedule(&self, scope: ScheduleScope, week: Week) -> Result<Vec<ScheduleDay>> {
        let mut cached = CachedWeek::new(self.timetable(scope, week).await?);
        let start = week.start.to_string();
        self.lesson_extras(&mut cached, scope, &start, true, |_, _| true)
            .await;
        Ok(Arc::unwrap_or_clone(cached.days))
    }

    /// Fetch the base week and merge reference data without requesting lesson details.
    pub(crate) async fn timetable(
        &self,
        scope: ScheduleScope,
        week: Week,
    ) -> Result<Vec<ScheduleDay>> {
        ensure!(
            matches!(scope, ScheduleScope::Group(_)) || scope == self.personal_scope(),
            "personal schedule does not match the session role"
        );
        let start = week.start.to_string();
        let fields = [("weekStart", start.as_str())];
        let result = match scope {
            ScheduleScope::Student => self.call(ServerFn::Student, &fields).await?,
            ScheduleScope::Teacher => self.call(ServerFn::Teacher, &fields).await?,
            ScheduleScope::Group(id) => {
                self.call(
                    ServerFn::Group,
                    &[("groupId", &id.to_string()), ("weekStart", &start)],
                )
                .await?
            }
        };
        if let Some(error) = server_error(&result) {
            return Err(error);
        }
        let (days, refs) = digital_week(&result)?;
        self.absorb_references(refs).await;
        Ok(days)
    }

    /// Keep completed requests when a slow lesson exceeds the shared time budget.
    pub(crate) async fn lesson_extras(
        &self,
        week: &mut CachedWeek,
        scope: ScheduleScope,
        week_start: &str,
        homework: bool,
        visible: impl Fn(&ScheduleDay, &Subject) -> bool,
    ) {
        if !self.teacher.is_empty() {
            return;
        }
        let group = match scope {
            ScheduleScope::Student => None,
            ScheduleScope::Group(id) => Some(id.to_string()),
            ScheduleScope::Teacher => return,
        };
        let group = group.as_deref();
        let mut wanted = HashSet::new();
        'days: for day in week.days.iter() {
            for subject in &day.subjects {
                let id = subject.extra_data.sheet;
                if id <= 0 || !visible(day, subject) {
                    continue;
                }
                let info = &subject.extended_data;
                for (needed, extra) in [
                    (homework && info.has_homework, Extra::Homework(id)),
                    (info.remote, Extra::Webinar(id)),
                ] {
                    if needed && !week.fetched.contains(&extra) {
                        wanted.insert(extra);
                        if wanted.len() == MAX_LESSON_EXTRAS {
                            break 'days;
                        }
                    }
                }
            }
        }
        let mut requests = stream::iter(wanted)
            .map(|extra| async move {
                let result = match extra {
                    Extra::Homework(id) => self.lesson_homework(id, group, week_start).await,
                    Extra::Webinar(id) => self.lesson_webinar(id, group, week_start).await,
                };
                (extra, result)
            })
            .buffer_unordered(4);
        let deadline = tokio::time::Instant::now() + Duration::from_secs(3);
        let mut results = HashMap::new();
        while let Ok(Some((extra, result))) =
            tokio::time::timeout_at(deadline, requests.next()).await
        {
            match result {
                Ok(value) => {
                    results.insert(extra, value);
                }
                Err(error) => tracing::debug!(%error, "lesson details unavailable"),
            }
        }
        // A successful empty result is final for this week. Failed requests can retry.
        week.fetched.extend(results.keys().copied());
        if results.is_empty() {
            return;
        }
        week.dirty = true;
        for subject in Arc::make_mut(&mut week.days)
            .iter_mut()
            .flat_map(|day| &mut day.subjects)
        {
            let id = subject.extra_data.sheet;
            let data = &mut subject.extra_data.homework;
            if subject.extended_data.has_homework
                && let Some(Some(task)) = results.get(&Extra::Homework(id))
            {
                let webinar = data.webinar.take();
                data.clone_from(task);
                data.webinar = webinar;
            }
            if subject.extended_data.remote
                && let Some(Some(link)) = results.get(&Extra::Webinar(id))
            {
                data.webinar.clone_from(&link.webinar);
            }
        }
    }

    /// Select the personal or group operation and encode the journal ID as a number.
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

    /// Ignore unavailable or blank links without affecting the assignment text.
    async fn lesson_webinar(
        &self,
        journal: i64,
        group: Option<&str>,
        week_start: &str,
    ) -> Result<Option<Homework>> {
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
            .map(|url| Homework {
                webinar: Some(url.into()),
                ..Homework::default()
            }))
    }

    /// Share the current reference data until a later week changes a lookup.
    pub async fn references(&self) -> Arc<ReferenceData> {
        self.digital_refs.read().await.clone()
    }

    /// Restore references for offline rendering.
    pub async fn seed_references(&self, refs: ReferenceData) {
        self.absorb_references(refs).await;
    }

    /// Preserve existing readers and avoid copying unchanged reference maps.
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

//! Download files listed in homework responses from the active session.

use super::*;

impl Workspace {
    fn digital_file(&self, id: i64) -> Option<DigitalFile> {
        self.digital_files
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&id)
            .cloned()
    }

    /// Resolve a display caption for an identifier listed by this session.
    pub fn document(&self, id: i64) -> Result<Document> {
        let file = self
            .digital_file(id)
            .context("file was not listed by this session")?;
        Ok(Document {
            id,
            caption: file_name(&file.caption, &file.extension, id),
        })
    }

    /// Stream an attachment to a temporary file owned by the returned path.
    ///
    /// The original journal, group and week determine the request URL.
    pub async fn download(&self, id: i64) -> Result<(tempfile::TempPath, String)> {
        let file = self
            .digital_file(id)
            .context("file was not listed by this session")?;
        let path = match &file.group {
            Some(group) => format!(
                "/api/timetable/groups/{group}/lessons/{}/files/{id}",
                file.journal
            ),
            None => format!(
                "/api/timetable/students/self/lessons/{}/files/{id}",
                file.journal
            ),
        };
        let mut url = self.base.join(&path)?;
        url.query_pairs_mut()
            .append_pair("weekStart", &file.week_start);
        self.fetch_file(url, file_name(&file.caption, &file.extension, id))
            .await
    }

    async fn fetch_file(&self, url: Url, caption: String) -> Result<(tempfile::TempPath, String)> {
        ensure!(
            url.origin() == self.base.origin()
                && url.username().is_empty()
                && url.password().is_none(),
            "file link must use the workspace origin without credentials"
        );
        let (response, _permit) = self
            .send(
                || {
                    self.http
                        .get(url.clone())
                        .timeout(Duration::from_secs(60))
                        .header("Referer", self.base.as_str())
                },
                false,
            )
            .await?;
        ensure_status(&response)?;
        ensure!(
            response
                .content_length()
                .is_none_or(|size| size <= FILE_LIMIT as u64),
            "file exceeds download limit"
        );
        let (file, path) = tempfile::NamedTempFile::new()?.into_parts();
        let mut file = tokio::fs::File::from_std(file);
        let mut stream = response.bytes_stream();
        let mut size = 0usize;
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.map_err(|e| e.without_url())?;
            size = size.saturating_add(chunk.len());
            ensure!(size <= FILE_LIMIT, "file exceeds download limit");
            file.write_all(&chunk).await?;
        }
        file.flush().await?;
        drop(file);
        Ok((path, caption))
    }
}

/// Supply a fallback caption and avoid appending an extension twice.
fn file_name(caption: &str, extension: &str, id: i64) -> String {
    let caption = if caption.is_empty() {
        format!("file_{id}")
    } else {
        caption.to_string()
    };
    let extension = extension.trim_start_matches('.');
    if extension.is_empty()
        || caption
            .to_lowercase()
            .ends_with(&format!(".{}", extension.to_lowercase()))
    {
        caption
    } else {
        format!("{caption}.{extension}")
    }
}

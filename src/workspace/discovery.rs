use super::*;
use regex::Regex;
use std::sync::LazyLock;

macro_rules! static_regex {
    ($name:ident, $pattern:literal) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($pattern).unwrap());
    };
}

static_regex!(SERVER_FN, r"/_serverFn/([0-9a-fA-F]{32,64})");
static_regex!(SCRIPTS, r#"["']([^"']+\.js(?:\?[^"']*)?)["']"#);
static_regex!(SCRIPT_SRC, r#"(?is)<script[^>]+src=["']([^"']+)["']"#);

impl Candidates {
    pub fn add(&mut self, text: &str) {
        for m in SERVER_FN.find_iter(text) {
            let path = m.as_str();
            let idx = m.start();
            let prev_fn = text[..idx]
                .rfind("/_serverFn/")
                .map(|i| i + "/_serverFn/".len())
                .unwrap_or(0);
            let next_fn = text[idx + path.len()..]
                .find("/_serverFn/")
                .map(|i| idx + path.len() + i)
                .unwrap_or(text.len());
            let after_idx = idx + path.len();

            let before_part = &text[prev_fn..idx];
            let start = before_part
                .rfind(';')
                .or_else(|| before_part.rfind('\n'))
                .map(|i| prev_fn + i + 1)
                .unwrap_or(prev_fn);

            let after_part = &text[after_idx..next_fn];
            let end = after_part
                .find(';')
                .or_else(|| after_part.find("createServerFn"))
                .map(|i| after_idx + i)
                .unwrap_or(next_fn);

            let snippet = &text[start..end];

            if snippet.contains("collegeId") || snippet.contains("fingerprint") {
                if self.digital_sign_in.is_none() {
                    self.digital_sign_in = Some(path.to_string());
                }
            } else if snippet.contains("groupId") && snippet.contains("weekStart") {
                if self.digital_group_schedule.is_none() {
                    self.digital_group_schedule = Some(path.to_string());
                }
            } else if snippet.contains("weekStart") {
                if snippet.contains("teacher") || snippet.contains("Teacher") {
                    if self.digital_teacher_schedule.is_none() {
                        self.digital_teacher_schedule = Some(path.to_string());
                    }
                } else if self.digital_student_schedule.is_none() {
                    self.digital_student_schedule = Some(path.to_string());
                }
            } else if (snippet.contains("revoke")
                || snippet.contains("logout")
                || snippet.contains("signOut")
                || snippet.contains("sign-out"))
                && self.digital_logout.is_none()
            {
                self.digital_logout = Some(path.to_string());
            }
        }
    }
}

pub fn script_urls(text: &str, base: &Url) -> Vec<Url> {
    let mut seen = HashSet::new();
    SCRIPT_SRC
        .captures_iter(text)
        .chain(SCRIPTS.captures_iter(text))
        .filter_map(|c| base.join(&c[1]).ok())
        .filter(|u| u.origin() == base.origin() && seen.insert(u.clone()))
        .take(MAX_CANDIDATES)
        .collect()
}

impl Workspace {
    /// Crawl the page and its scripts once per deployment; `force` skips a cached crawl unless
    /// another session already refreshed it since this session last looked.
    pub async fn discover(&self, force: bool) -> Result<Candidates> {
        let mut shared = self.discovery.lock().await;
        let seen = self.discovery_seen.load(Ordering::Relaxed);
        if let Some(candidates) = &shared.candidates
            && (!force || shared.generation > seen)
        {
            self.discovery_seen
                .store(shared.generation, Ordering::Relaxed);
            return Ok(candidates.clone());
        }
        let candidates = self.crawl().await?;
        shared.generation += 1;
        shared.candidates = Some(candidates.clone());
        self.discovery_seen
            .store(shared.generation, Ordering::Relaxed);
        Ok(candidates)
    }

    async fn crawl(&self) -> Result<Candidates> {
        let root = self.base.join("/")?;
        let html = self.get_text(root.clone()).await?;
        let mut candidates = Candidates::default();
        candidates.add(&html);
        let mut queue: VecDeque<_> = script_urls(&html, &root).into();
        let mut seen = HashSet::new();
        while !queue.is_empty() && seen.len() < MAX_SCRIPTS {
            let mut batch = Vec::new();
            while batch.len() < 4 && seen.len() < MAX_SCRIPTS {
                let Some(url) = queue.pop_front() else { break };
                if url.origin() == self.base.origin() && seen.insert(url.clone()) {
                    batch.push(url);
                }
            }
            let results = stream::iter(batch.into_iter().map(|url| async move {
                let result = self.get_text(url.clone()).await;
                (url, result)
            }))
            .boxed()
            .buffered(4)
            .collect::<Vec<_>>()
            .await;
            for (url, result) in results {
                if let Ok(text) = result {
                    candidates.add(&text);
                    for next in script_urls(&text, &url) {
                        if !seen.contains(&next) && queue.len() < 256 {
                            queue.push_back(next);
                        }
                    }
                }
            }
        }
        Ok(candidates)
    }
}

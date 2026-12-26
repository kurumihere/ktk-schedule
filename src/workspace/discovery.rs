//! Match supported KTK client operations to server function paths after a site update.

use super::*;
use regex::Regex;
use std::sync::LazyLock;
use std::time::Instant;

macro_rules! static_regex {
    ($name:ident, $pattern:literal) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($pattern).unwrap());
    };
}

// The client builds URLs at runtime. Join local handler names to their uses
// within one bundle, since minified names can be reused in other bundles.
static_regex!(
    HANDLER,
    r#"([\w$]+)=[\w$]+\(\{method:[`"'](GET|POST)[`"']\}\)\.middleware\(\[([\w$,]+)\]\)\.handler\([\w$]+\([`"']([a-f0-9]{64})[`"']\)\)"#
);
static_regex!(
    SIGN_IN,
    r"([\w$]+)=[\w$]+\(\{accessPolicy:[\w$]+\.signIn\}\)"
);
static_regex!(
    QUERY,
    r"queryKey:[\w$]+\.(ownStudentWeek|ownTeacherWeek|groupWeek|ownStudentLessonHomework|ownStudentLessonWebinar)\([\w$,]+\),queryFn:\((?:\{signal:[\w$]+\})?\)=>([\w$]+)\(\{data:"
);
static_regex!(
    SCRIPT,
    r#"(?is)<(?:script\b[^>]*?\bsrc|link\b[^>]*?\bhref)\s*=\s*["']([^"']+\.m?js(?:\?[^"']*)?)["']"#
);

static_regex!(
    IMPORT,
    r#"\b(?:from\s*|import\s*(?:\(\s*)?)["'`]((?:\.{1,2}/|/)[^"'`\s]+\.m?js(?:\?[^"'`\s]*)?)["'`]"#
);

const MAX_SCRIPTS: usize = 64;

/// Endpoint paths associated with each recognized operation.
#[derive(Default)]
pub struct Candidates {
    paths: HashMap<ServerFn, HashSet<String>>,
}

impl Candidates {
    /// Match handler declarations to their uses within a single JavaScript bundle.
    pub fn add(&mut self, text: &str) {
        if !text.contains(".handler(") {
            return;
        }
        let policies: HashSet<_> = SIGN_IN
            .captures_iter(text)
            .map(|c| c.extract::<1>().1[0])
            .collect();
        let mut gets = HashMap::new();
        for (_, [name, method, middleware, id]) in HANDLER.captures_iter(text).map(|c| c.extract())
        {
            if method == "GET" {
                gets.entry(name).or_insert_with(HashSet::new).insert(id);
            } else if policies.contains(middleware) {
                self.record(ServerFn::SignIn, id);
            }
        }
        for (_, [key, name]) in QUERY.captures_iter(text).map(|c| c.extract()) {
            let function = match key {
                "ownStudentWeek" => ServerFn::Student,
                "ownTeacherWeek" => ServerFn::Teacher,
                "groupWeek" => ServerFn::Group,
                "ownStudentLessonHomework" => ServerFn::StudentHomework,
                "ownStudentLessonWebinar" => ServerFn::StudentWebinar,
                _ => continue,
            };
            if let Some(ids) = gets.get(name) {
                for id in ids {
                    self.record(function, id);
                }
            }
        }
    }

    fn record(&mut self, function: ServerFn, id: &str) {
        self.paths
            .entry(function)
            .or_default()
            .insert(format!("/_serverFn/{id}"));
    }

    /// Return a path only when all matches agree on one endpoint.
    pub fn path(&self, function: ServerFn) -> Option<&str> {
        let paths = self.paths.get(&function)?;
        if paths.len() != 1 {
            return None;
        }
        paths.iter().next().map(String::as_str)
    }
}

/// Collect distinct same-origin scripts without embedded credentials.
pub fn script_urls(html: &str, base: &Url) -> Vec<Url> {
    let mut seen = HashSet::new();
    script_links(&SCRIPT, html, base, &mut seen).collect()
}

fn script_links<'a>(
    pattern: &'a Regex,
    html: &'a str,
    base: &'a Url,
    seen: &'a mut HashSet<Url>,
) -> impl Iterator<Item = Url> + 'a {
    let remaining = MAX_SCRIPTS - seen.len();
    pattern
        .captures_iter(html)
        .filter_map(move |c| base.join(&c[1]).ok())
        .map(|mut url| {
            url.set_fragment(None);
            url
        })
        .filter(move |u| {
            u.origin() == base.origin()
                && u.username().is_empty()
                && u.password().is_none()
                && seen.insert(u.clone())
        })
        .take(remaining)
}

impl Workspace {
    /// Share discovery results across sessions and throttle unsuccessful scans.
    pub(super) async fn discover(&self, function: ServerFn) -> Option<String> {
        let mut shared = self.discovery.lock().await;
        // Bound repeated lookups even when a deployment cannot be recognized.
        if shared
            .checked
            .is_none_or(|at| at.elapsed() >= Duration::from_secs(300))
        {
            shared.candidates =
                match tokio::time::timeout(Duration::from_secs(8), self.scan_scripts()).await {
                    Ok(Ok(candidates)) => candidates,
                    _ => {
                        tracing::warn!("could not refresh server function addresses");
                        Candidates::default()
                    }
                };
            shared.checked = Some(Instant::now());
        }
        shared.candidates.path(function).map(str::to_owned)
    }

    async fn scan_scripts(&self) -> Result<Candidates> {
        let root = self.base.join("/")?;
        let html = self.get_text(root.clone()).await?;
        let mut candidates = Candidates::default();
        let mut pending = script_urls(&html, &root);
        let mut seen = pending.iter().cloned().collect();
        while !pending.is_empty() {
            let mut scripts = stream::iter(std::mem::take(&mut pending))
                .map(|url| async move {
                    let text = self.get_text(url.clone()).await;
                    (url, text)
                })
                .buffer_unordered(4);
            while let Some((url, result)) = scripts.next().await {
                if let Ok(text) = result {
                    candidates.add(&text);
                    pending.extend(script_links(&IMPORT, &text, &url, &mut seen));
                }
            }
        }
        Ok(candidates)
    }
}

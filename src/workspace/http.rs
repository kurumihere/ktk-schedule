//! Same-origin HTTP requests with shared concurrency and response size limits.

use super::*;

pub(super) const JSON_LIMIT: usize = 4 * 1024 * 1024;
const USER_AGENT: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/156.0.0.0 Safari/537.36";

/// Allow only same-origin redirects without credentials.
pub(super) fn http_client(base: &Url, jar: Arc<Jar>) -> Result<HttpClient> {
    let origin = base.origin();
    let mut headers = HeaderMap::new();
    for (name, value) in [
        ("sec-fetch-site", "same-origin"),
        ("sec-fetch-mode", "cors"),
        ("sec-fetch-dest", "empty"),
    ] {
        headers.insert(name, HeaderValue::from_static(value));
    }
    Ok(HttpClient::builder()
        .cookie_provider(jar)
        .default_headers(headers)
        .user_agent(USER_AGENT)
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(15))
        .redirect(reqwest::redirect::Policy::custom(move |attempt| {
            if attempt.previous().len() >= 5 {
                attempt.error("too many redirects")
            } else if attempt.url().origin() != origin {
                attempt.error("cross-origin redirect is forbidden")
            } else if !attempt.url().username().is_empty() || attempt.url().password().is_some() {
                attempt.error("redirect credentials are forbidden")
            } else {
                attempt.follow()
            }
        }))
        .build()?)
}

impl Workspace {
    /// Send under a request permit, retrying idempotent requests on 5xx, connection errors
    /// and timeouts. The permit is returned so the caller reads the body under it.
    pub(super) async fn send(
        &self,
        request: impl Fn() -> RequestBuilder,
        idempotent: bool,
    ) -> Result<(Response, SemaphorePermit<'_>)> {
        let attempts = if idempotent { 3 } else { 1 };
        let mut attempt = 0;
        loop {
            let permit = self.permits.acquire().await?;
            attempt += 1;
            let retry = attempt < attempts;
            match request().send().await {
                Ok(response) if retry && response.status().is_server_error() => (),
                Ok(response) => return Ok((response, permit)),
                Err(error) if retry && (error.is_connect() || error.is_timeout()) => (),
                Err(error) => return Err(error.without_url().into()),
            }
            drop(permit);
            tokio::time::sleep(Duration::from_millis(100 << (attempt - 1))).await;
        }
    }

    /// Resolve a site function path and reject a change of origin.
    pub(super) fn endpoint_url(&self, path: &str) -> Result<Url> {
        ensure!(!path.is_empty(), "workspace endpoint unavailable");
        let url = self.base.join(path)?;
        ensure!(
            url.origin() == self.base.origin(),
            "API endpoint has a different origin"
        );
        Ok(url)
    }

    async fn request(&self, url: Url, limit: usize) -> Result<Vec<u8>> {
        let (response, _permit) = self
            .send(
                || {
                    self.http
                        .get(url.clone())
                        .header("Referer", self.base.as_str())
                        .header("Accept", "application/json,text/html,*/*")
                        .header("X-Requested-With", "XMLHttpRequest")
                },
                true,
            )
            .await?;
        ensure_status(&response)?;
        read_body(response, limit).await
    }

    pub(super) async fn get_text(&self, url: Url) -> Result<String> {
        Ok(String::from_utf8(self.request(url, JSON_LIMIT).await?)?)
    }
}

/// Accept only complete HTTP 200 responses.
pub(super) fn ensure_status(response: &Response) -> Result<()> {
    if response.status() != StatusCode::OK {
        return Err(ApiError(Some(response.status())).into());
    }
    Ok(())
}

/// Enforce the size limit while streaming, including when the server omits the length.
pub(super) async fn read_body(response: Response, limit: usize) -> Result<Vec<u8>> {
    ensure!(
        response
            .content_length()
            .is_none_or(|size| size <= limit as u64),
        "response exceeds size limit"
    );
    let mut bytes = Vec::new();
    let mut stream = response.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| e.without_url())?;
        ensure!(
            bytes.len().saturating_add(chunk.len()) <= limit,
            "response exceeds size limit"
        );
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

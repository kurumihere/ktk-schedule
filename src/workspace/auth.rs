//! Create and restore authenticated clients without retaining login passwords.

use super::*;

/// Keep the device identifier stable across logins.
fn device_fingerprint(login: &str, device: &str) -> String {
    use sha2::{Digest, Sha256};
    let hash = Sha256::new()
        .chain_update(login.as_bytes())
        .chain_update(device.as_bytes())
        .finalize();
    hash[..16].iter().map(|b| format!("{b:02x}")).collect()
}

impl Workspace {
    /// Authenticate a new cookie jar and populate the role returned by the site.
    pub async fn login(site: &Site, login: &str, password: &str) -> Result<Self> {
        let mut this = Self::new(site, Arc::new(Jar::default()))?;
        this.digital_login(&site.device, login, password).await?;
        Ok(this)
    }

    async fn digital_login(&mut self, device: &str, login: &str, password: &str) -> Result<()> {
        let (login, password) = (login.trim(), password.trim());
        let fingerprint = device_fingerprint(login, device);
        let result = self
            .call(
                ServerFn::SignIn,
                &[
                    ("collegeId", login),
                    ("password", password),
                    ("fingerprint", &fingerprint),
                ],
            )
            .await?;
        let user = &result["user"];
        if user.is_null() {
            let message = result["error"]["appError"]["message"]
                .as_str()
                .or_else(|| result["error"]["message"].as_str())
                .unwrap_or("unauthorized");
            return Err(CredentialsRejected(message.into()).into());
        }
        self.session_id = result["session"]["id"]
            .as_str()
            .or_else(|| user["session"]["id"].as_str())
            .unwrap_or_default()
            .into();
        if user["isStudent"].as_bool().unwrap_or(true) {
            self.group = positive_id(&user["group"]).unwrap_or(0);
            self.subgroup = find_subgroup(user).unwrap_or_default().into();
        } else {
            self.teacher = user["hash"]
                .as_str()
                .filter(|s| !s.is_empty())
                .unwrap_or("teacher")
                .into();
            self.group = 0;
        }
        Ok(())
    }

    /// Restore the cookie jar without contacting the site.
    pub fn from_session(site: &Site, record: &SessionRecord) -> Result<Self> {
        let jar = Arc::new(Jar::default());
        for pair in record
            .cookie
            .split(';')
            .map(str::trim)
            .filter(|p| !p.is_empty())
        {
            jar.add_cookie_str(pair, &site.base);
        }
        ensure!(
            jar.cookies(&site.base).is_some(),
            "saved session has no usable cookie"
        );
        let mut this = Self::new(site, jar)?;
        let endpoints = this.endpoints.get_mut();
        endpoints.personal.clone_from(&record.personal_endpoint);
        endpoints.group.clone_from(&record.group_endpoint);
        this.subgroup = record.subgroup.clone();
        this.group = record.group;
        this.teacher = record.teacher.clone();
        this.session_id = record.session_id.clone();
        Ok(this)
    }

    /// Capture the current cookies and endpoint choices for encrypted storage.
    pub async fn session_record(&self) -> SessionRecord {
        let ep = self.endpoints.read().await;
        SessionRecord {
            cookie: self.cookie_header(),
            session_id: self.session_id.clone(),
            group: self.group,
            subgroup: self.subgroup.clone(),
            teacher: self.teacher.clone(),
            personal_endpoint: ep.personal.clone(),
            group_endpoint: ep.group.clone(),
        }
    }

    /// Return only cookies applicable to the configured site origin.
    pub fn cookie_header(&self) -> String {
        self.jar
            .cookies(&self.base)
            .and_then(|header| header.to_str().ok().map(Into::into))
            .unwrap_or_default()
    }

    /// Request logout when the site supplied a session identifier.
    pub async fn revoke_session(&self) -> Result<()> {
        if self.session_id.is_empty() {
            return Ok(());
        }
        let result = self
            .call(ServerFn::Logout, &[("id", &self.session_id)])
            .await?;
        server_error(&result).map_or(Ok(()), Err)
    }
}

/// Search nested profile fields for a recognized subgroup label.
fn find_subgroup(value: &Value) -> Option<&'static str> {
    match value {
        Value::Object(map) => map
            .iter()
            .filter(|(k, _)| k.to_lowercase().contains("subgroup"))
            .find_map(|(_, v)| {
                personal_subgroup(&v.as_str().map(Into::into).unwrap_or_else(|| v.to_string()))
            })
            .or_else(|| map.values().find_map(find_subgroup)),
        Value::Array(values) => values.iter().find_map(find_subgroup),
        _ => None,
    }
}

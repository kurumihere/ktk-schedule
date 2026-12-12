#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Language {
    Ru,
    #[default]
    En,
}

impl Language {
    pub fn parse(code: &str) -> Option<Self> {
        match code {
            "ru" => Some(Self::Ru),
            "en" => Some(Self::En),
            _ => None,
        }
    }

    pub fn from_telegram(code: Option<&str>) -> Self {
        code.and_then(|s| s.split(['-', '_']).next())
            .and_then(|s| Self::parse(&s.to_ascii_lowercase()))
            .unwrap_or_default()
    }

    pub fn code(self) -> &'static str {
        match self {
            Self::Ru => "ru",
            Self::En => "en",
        }
    }

    pub fn sync_scope<T>(self, work: impl FnOnce() -> T) -> T {
        LANGUAGE.sync_scope(self, work)
    }

    pub async fn scope<F: Future>(self, work: F) -> F::Output {
        LANGUAGE.scope(self, work).await
    }
}

// Each update and notification has its own language, including concurrent inline requests.
tokio::task_local! { static LANGUAGE: Language; }

pub fn current() -> Language {
    LANGUAGE.try_with(|lang| *lang).unwrap_or_default()
}

include!(concat!(env!("OUT_DIR"), "/messages.rs"));

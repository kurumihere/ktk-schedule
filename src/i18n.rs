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

pub use fluent_bundle::{FluentArgs, FluentValue};
use fluent_bundle::{FluentResource, concurrent::FluentBundle};
use std::sync::LazyLock;

type Bundle = FluentBundle<FluentResource>;

fn bundle(lang: Language, source: &str) -> Bundle {
    let locale: unic_langid::LanguageIdentifier = lang.code().parse().unwrap();
    let mut bundle = FluentBundle::new_concurrent(vec![locale]);
    // Keep Telegram commands copyable without invisible direction markers.
    bundle.set_use_isolating(false);
    bundle
        .add_resource(FluentResource::try_new(source.to_owned()).unwrap())
        .unwrap();
    bundle
}

pub fn translate(id: &str, args: &FluentArgs<'_>) -> String {
    static EN: LazyLock<Bundle> =
        LazyLock::new(|| bundle(Language::En, include_str!("../locales/en.ftl")));
    static RU: LazyLock<Bundle> =
        LazyLock::new(|| bundle(Language::Ru, include_str!("../locales/ru.ftl")));
    let bundle = match current() {
        Language::En => &EN,
        Language::Ru => &RU,
    };
    let pattern = bundle
        .get_message(id)
        .and_then(|m| m.value())
        .expect("message checked at build time");
    let mut errors = Vec::new();
    let text = bundle.format_pattern(pattern, Some(args), &mut errors);
    if !errors.is_empty() {
        tracing::warn!(id, "Fluent formatting failed");
    }
    text.into_owned()
}

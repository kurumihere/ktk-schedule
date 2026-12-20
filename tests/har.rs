//! Optional replay of local HAR fixtures.
use base64::Engine;
use ktk_schedule::{
    model::*,
    workspace::{Candidates, ServerFn},
};
use serde_json::Value;

#[tokio::test]
#[ignore = "requires KTK_HAR_PATH pointing to a private local HAR"]
async fn replay_captured_digital_environment_without_contacting_college() -> anyhow::Result<()> {
    let archive: Value = serde_json::from_slice(&std::fs::read(std::env::var("KTK_HAR_PATH")?)?)?;
    let entries = archive["log"]["entries"].as_array().unwrap();
    let mut verified_weeks = 0;
    let mut scripts = Candidates::default();
    let mut script_text = String::new();
    let (mut sign_in, mut personal, mut group) = (None, None, None);
    for entry in entries {
        let url: reqwest::Url = entry["request"]["url"].as_str().unwrap().parse()?;
        if url.host_str() != Some("ktk.education-system.ru") || entry["response"]["status"] != 200 {
            continue;
        }
        let content = &entry["response"]["content"];
        let Some(text) = content["text"].as_str() else {
            continue;
        };
        let bytes = if content["encoding"] == "base64" {
            base64::engine::general_purpose::STANDARD.decode(text)?
        } else {
            text.as_bytes().to_vec()
        };
        if content["mimeType"]
            .as_str()
            .is_some_and(|m| m.contains("javascript"))
        {
            let text = String::from_utf8_lossy(&bytes);
            scripts.add(&text);
            script_text.push_str(&text);
            continue;
        }
        if url.path().starts_with("/_serverFn/") {
            let payload = url
                .query_pairs()
                .find(|(k, _)| k == "payload")
                .map(|(_, v)| v.into_owned())
                .or_else(|| {
                    entry["request"]["postData"]["text"]
                        .as_str()
                        .map(Into::into)
                });
            if let Some(payload) = payload {
                let request: Value = serde_json::from_str(&payload)?;
                let data = decode_seroval(&request["t"])?;
                let mut keys: Vec<_> = data["data"]
                    .as_object()
                    .map(|m| m.keys().map(String::as_str).collect())
                    .unwrap_or_default();
                keys.sort_unstable();
                let path = Some(url.path().to_owned());
                match keys.as_slice() {
                    ["collegeId", "fingerprint", "password"] => sign_in = path,
                    ["weekStart"] => personal = path,
                    ["groupId", "weekStart"] => group = path,
                    _ => (),
                }
            }
        }
        let value: Value = match serde_json::from_slice(&bytes) {
            Ok(v) => v,
            Err(_) => continue,
        };
        // Check for undecoded JavaScript escapes.
        assert!(
            !contains_seroval_escape(&decode_seroval(&value)?),
            "decoded server function response still contains seroval escapes"
        );
        if let Ok((days, refs)) = parse_digital_schedule(&value) {
            assert!(!days.is_empty(), "digital schedule parsed empty days");
            let total_subjects: usize = days.iter().map(|d| d.subjects.len()).sum();
            if total_subjects > 0 {
                assert!(!refs.halls.is_empty(), "scheduled week had empty halls");
            }
            verified_weeks += 1;
        }
    }
    assert!(verified_weeks > 0, "no digital schedule weeks found in HAR");
    // Only captured bundles can contribute to endpoint discovery.
    let mut verified_functions = Vec::new();
    for (name, discovered, observed) in [
        ("sign-in", scripts.path(ServerFn::SignIn), &sign_in),
        (
            "personal schedule",
            scripts.path(ServerFn::Student),
            &personal,
        ),
        ("group schedule", scripts.path(ServerFn::Group), &group),
    ] {
        let Some(path) = observed else { continue };
        if script_text.contains(path.trim_start_matches("/_serverFn/")) {
            assert_eq!(discovered, observed.as_deref(), "{name} server function");
            verified_functions.push(name);
        }
    }
    println!(
        "Digital environment HAR replay passed: {verified_weeks} schedule weeks; observed sign-in={} personal={} group={}; discovery verified for {verified_functions:?}",
        sign_in.is_some(),
        personal.is_some(),
        group.is_some()
    );
    Ok(())
}

/// `\x3C` is seroval's escape for `<`; JSON itself never produces it.
fn contains_seroval_escape(value: &Value) -> bool {
    match value {
        Value::String(s) => s.contains("\\x3C"),
        Value::Array(items) => items.iter().any(contains_seroval_escape),
        Value::Object(map) => map.iter().any(|(k, v)| {
            contains_seroval_escape(&Value::String(k.clone())) || contains_seroval_escape(v)
        }),
        _ => false,
    }
}

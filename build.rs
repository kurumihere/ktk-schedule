use serde_json::Value;
use std::{collections::BTreeMap, env, fmt::Write, fs, path::PathBuf};

fn catalog(code: &str) -> BTreeMap<String, Value> {
    let path = format!("locales/{code}.json");
    println!("cargo:rerun-if-changed={path}");
    let mut messages: BTreeMap<String, Value> =
        serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    // Multi-line messages are stored one line per entry for easier editing.
    for (key, value) in &mut messages {
        if let Value::Array(lines) = value
            && !matches!(key.as_str(), "DAYS" | "MONTHS")
        {
            *value = Value::String(
                lines
                    .iter()
                    .map(|line| line.as_str().expect("expected text"))
                    .collect::<Vec<_>>()
                    .join("\n"),
            );
        }
    }
    messages
}

fn main() {
    let ru = catalog("ru");
    let en = catalog("en");
    assert!(
        ru.keys().eq(en.keys()),
        "ru.json and en.json must have identical keys"
    );
    // Literal format strings let rustc check named arguments in both languages.
    let mut output = String::from("#[macro_export]\nmacro_rules! tr {\n");
    for (key, russian) in &ru {
        assert!(key.bytes().all(|c| c.is_ascii_uppercase() || c == b'_'));
        let english = &en[key];
        let (args, values) = match key.as_str() {
            "DAYS" | "MONTHS" => {
                let size = if key == "DAYS" { 7 } else { 12 };
                (
                    "",
                    [russian, english].map(|v| {
                        let entries: Vec<String> = serde_json::from_value(v.clone()).unwrap();
                        assert_eq!(entries.len(), size);
                        format!("{entries:?}")
                    }),
                )
            }
            _ => {
                let texts = [russian, english].map(|v| v.as_str().expect("expected text"));
                assert!(texts.iter().all(|s| !s.trim().is_empty()));
                if texts.iter().any(|s| s.contains('{')) {
                    (
                        ", $($args:tt)+",
                        texts.map(|s| format!("format!({s:?}, $($args)+)")),
                    )
                } else {
                    ("", texts.map(|s| format!("{s:?}")))
                }
            }
        };
        let [r, e] = values;
        writeln!(
            output,
            "({key}{args}) => {{ match $crate::i18n::current() {{
            $crate::i18n::Language::Ru => {r},
            $crate::i18n::Language::En => {e},
        }} }};"
        )
        .unwrap();
    }
    output.push_str("}\n");
    fs::write(
        PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("messages.rs"),
        output,
    )
    .unwrap();
}

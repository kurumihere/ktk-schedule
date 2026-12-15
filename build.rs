use fluent_syntax::ast::{Entry, Expression, InlineExpression, Pattern, PatternElement};
use std::{
    collections::{BTreeMap, BTreeSet},
    env,
    fmt::Write,
    fs,
    path::PathBuf,
};

#[derive(Default)]
struct Message {
    text: String,
    vars: BTreeSet<String>,
}

impl Message {
    fn read(&mut self, pattern: &Pattern<&str>) {
        for element in &pattern.elements {
            let expr = match element {
                PatternElement::TextElement { value } => {
                    self.text.push_str(value);
                    continue;
                }
                PatternElement::Placeable { expression } => expression,
            };
            let variable = match expr {
                Expression::Inline(inner) => inner,
                Expression::Select { selector, variants } => {
                    for variant in variants {
                        self.read(&variant.value);
                    }
                    selector
                }
            };
            let InlineExpression::VariableReference { id } = variable else {
                panic!("Unsupported Fluent expression: {variable:?}")
            };
            self.vars.insert(id.name.to_owned());
        }
    }
}

fn catalog(code: &str) -> BTreeMap<String, Message> {
    let path = format!("locales/{code}.ftl");
    println!("cargo:rerun-if-changed={path}");
    let source = fs::read_to_string(&path).unwrap();
    let resource = fluent_syntax::parser::parse(source.as_str())
        .unwrap_or_else(|(_, errors)| panic!("{path}: {errors:?}"));
    let mut messages = BTreeMap::new();
    for entry in resource.body {
        let Entry::Message(m) = entry else { continue };
        let id = m.id.name;
        let mut message = Message::default();
        message.read(m.value.as_ref().expect("expected message value"));
        assert!(
            messages.insert(id.to_owned(), message).is_none(),
            "duplicate {id} in {path}"
        );
    }
    messages
}

fn git(args: &[&str]) -> Option<String> {
    let output = std::process::Command::new("git").args(args).output().ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

fn revision() -> Option<String> {
    println!("cargo:rerun-if-env-changed=KTK_BUILD_REVISION");
    if let Ok(hash) = env::var("KTK_BUILD_REVISION") {
        return Some(hash);
    }

    // HEAD changes on checkout, the branch ref changes on commit.
    let head = git(&["rev-parse", "--git-path", "HEAD"])?;
    println!("cargo:rerun-if-changed={head}");
    if let Some(branch) = git(&["symbolic-ref", "-q", "HEAD"])
        && let Some(path) = git(&["rev-parse", "--git-path", &branch])
    {
        println!("cargo:rerun-if-changed={path}");
    }
    git(&["rev-parse", "--short=7", "HEAD"])
}

fn main() {
    if let Some(hash) = revision() {
        println!("cargo:rustc-env=KTK_REVISION={hash}");
    }

    let en = catalog("en");
    let ru = catalog("ru");
    assert_eq!(en.keys().collect::<Vec<_>>(), ru.keys().collect::<Vec<_>>());
    let mut output = String::from("#[macro_export]\nmacro_rules! tr {\n");
    for (id, message) in &en {
        let key = id.replace('-', "_").to_ascii_uppercase();
        assert_eq!(message.vars, ru[id].vars, "parameters for {id}");
        if message.vars.is_empty() {
            literal(
                &mut output,
                &key,
                format!("{:?}", message.text),
                format!("{:?}", ru[id].text),
            );
        } else {
            // Struct fields check missing, duplicate and unknown arguments in any order.
            let fields = message
                .vars
                .iter()
                .map(|name| format!("{name}: $crate::i18n::FluentValue<'a>,"))
                .collect::<String>();
            writeln!(
                output,
                r#"({key}, $($name:ident = $value:expr),+ $(,)?) => {{{{
                struct Args<'a> {{ {fields} }}
                let input = Args {{ $($name: ($value).into()),+ }};
                let mut args = $crate::i18n::FluentArgs::new();
                $(args.set(stringify!($name), input.$name);)+
                $crate::i18n::translate("{id}", &args)
            }}}};"#
            )
            .unwrap();
        }
    }
    for (key, prefix, size) in [("DAYS", "day", 7), ("MONTHS", "month", 12)] {
        let [e, r] = [&en, &ru].map(|catalog| {
            let names = (1..=size)
                .map(|i| {
                    let m = &catalog[&format!("{prefix}-{i}")];
                    assert!(m.vars.is_empty());
                    &m.text
                })
                .collect::<Vec<_>>();
            format!("{names:?}")
        });
        literal(&mut output, key, e, r);
    }
    output.push_str("}\n");
    fs::write(
        PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("messages.rs"),
        output,
    )
    .unwrap();
}

fn literal(output: &mut String, key: &str, en: String, ru: String) {
    writeln!(
        output,
        "({key}) => {{ match $crate::i18n::current() {{
        $crate::i18n::Language::Ru => {ru},
        $crate::i18n::Language::En => {en},
    }} }};"
    )
    .unwrap();
}

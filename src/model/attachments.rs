use super::*;

// Bound both persisted attachment lists and the work done by a single command.
pub const MAX_ATTACHMENTS: usize = 64;

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "PascalCase")]
pub struct Homework {
    pub task: Option<String>,
    pub deadline: Option<String>,
    pub webinar: Option<String>,
    #[serde(deserialize_with = "file_ids")]
    pub files: Vec<i64>,
}

fn file_ids<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<Vec<i64>, D::Error> {
    use serde::de::{Error, SeqAccess, Visitor};

    struct FileIds;

    impl<'de> Visitor<'de> for FileIds {
        type Value = Vec<i64>;

        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("a list of file IDs")
        }

        fn visit_seq<A: SeqAccess<'de>>(
            self,
            mut seq: A,
        ) -> std::result::Result<Self::Value, A::Error> {
            let mut ids = Vec::new();
            while let Some(id) = seq.next_element::<i64>()? {
                if ids.len() == MAX_ATTACHMENTS {
                    return Err(A::Error::custom("too many attachments"));
                }
                if id <= 0 {
                    return Err(A::Error::custom("invalid file ID"));
                }
                ids.push(id);
            }
            Ok(ids)
        }
    }

    d.deserialize_seq(FileIds)
}

pub fn lesson_file_ids(subjects: &[&Subject]) -> Result<Vec<i64>> {
    limited_file_ids(
        subjects
            .iter()
            .flat_map(|s| s.extra_data.homework.files.iter().copied()),
    )
}

pub fn limited_file_ids(ids: impl IntoIterator<Item = i64>) -> Result<Vec<i64>> {
    let mut seen = HashSet::new();
    for id in ids.into_iter().filter(|id| *id > 0) {
        seen.insert(id);
        ensure!(
            seen.len() <= MAX_ATTACHMENTS,
            "too many file references (maximum {MAX_ATTACHMENTS})"
        );
    }
    let mut ids: Vec<_> = seen.into_iter().collect();
    ids.sort_unstable();
    Ok(ids)
}

nullable_record! {
    pub struct Document {
        #[serde(rename = "ID")]
        pub id: i64,
        pub caption: String,
    }
}

//! Room names, lesson types and bell presets accumulated across weeks.

use super::*;

nullable_record! {
    /// A classroom number with an optional building code.
    #[derive(PartialEq)]
    pub struct Hall {
        #[serde(rename = "ID")]
        pub id: i64,
        pub number: String,
        pub building: String,
    }
}

impl Hall {
    /// Split a legacy combined label when a separate building code is absent.
    pub fn parts(&self) -> (&str, &str) {
        if !self.building.is_empty() {
            (self.number.as_str(), self.building.as_str())
        } else if let Some((num, b)) = self.number.split_once(" (")
            && let Some(b) = b.strip_suffix(')')
            && !b.is_empty()
        {
            (num, b)
        } else {
            (self.number.as_str(), "")
        }
    }

    /// Include the building only when it helps distinguish rooms.
    pub fn display(&self, show_building: bool) -> String {
        let (num, b) = self.parts();
        if show_building && !b.is_empty() {
            format!("{num} ({b})")
        } else {
            num.to_string()
        }
    }
}

nullable_record! {
    /// Duration and following break for a single teaching slot.
    #[derive(PartialEq)]
    pub struct Call {
        pub r#break: i64,
        pub duration: i64,
        pub pair_number: i64,
    }
}

nullable_record! {
    /// A starting time and ordered sequence of teaching slots.
    #[derive(PartialEq)]
    pub struct Preset {
        #[serde(rename = "ID")]
        pub id: i64,
        pub begin: String,
        pub call_set: Vec<Call>,
    }
}

nullable_record! {
    /// The site label associated with a lesson type identifier.
    #[derive(PartialEq)]
    pub struct PairType {
        #[serde(rename = "ID")]
        pub id: i64,
        pub name: String,
    }
}

/// Lookup tables required to render a saved week without contacting KTK.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct ReferenceData {
    pub halls: HashMap<i64, Hall>,
    pub presets: HashMap<i64, Preset>,
    pub types: HashMap<i64, PairType>,
}

impl ReferenceData {
    /// Return whether all three lookup tables are empty.
    pub fn is_empty(&self) -> bool {
        self.halls.is_empty() && self.presets.is_empty() && self.types.is_empty()
    }

    /// Check whether every incoming entry already has the same value.
    pub(crate) fn contains(&self, other: &Self) -> bool {
        fn includes<V: PartialEq>(current: &HashMap<i64, V>, incoming: &HashMap<i64, V>) -> bool {
            incoming
                .iter()
                .all(|(id, value)| current.get(id) == Some(value))
        }
        includes(&self.halls, &other.halls)
            && includes(&self.presets, &other.presets)
            && includes(&self.types, &other.types)
    }

    /// Replace changed entries while retaining data used by other weeks. Return whether anything changed.
    pub fn merge(&mut self, other: ReferenceData) -> bool {
        fn absorb<V: PartialEq>(into: &mut HashMap<i64, V>, from: HashMap<i64, V>) -> bool {
            let mut changed = false;
            for (id, value) in from {
                if into.get(&id) != Some(&value) {
                    into.insert(id, value);
                    changed = true;
                }
            }
            changed
        }
        // Non-short-circuiting `|`: every map must be merged.
        absorb(&mut self.halls, other.halls)
            | absorb(&mut self.presets, other.presets)
            | absorb(&mut self.types, other.types)
    }
}

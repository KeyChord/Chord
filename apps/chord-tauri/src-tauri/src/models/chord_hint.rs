use super::Key;
use regex::Regex;
use serde::{Serialize, Serializer};
use typeshare::typeshare;

#[typeshare]
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChordHint {
    #[typeshare(typescript(
        type = "{ keys: string[] } | { regex: string } | { range: { prefix: string[], keys: string[] } }"
    ))]
    pub pattern: ChordHintPattern,
    pub raw_pattern: String,
    pub description: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ChordHintPattern {
    Keys(Vec<Key>),
    Regex(#[serde(serialize_with = "serialize_regex")] Regex),
    Range { prefix: Vec<Key>, keys: Vec<Key> },
}

fn serialize_regex<S: Serializer>(regex: &Regex, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(regex.as_str())
}

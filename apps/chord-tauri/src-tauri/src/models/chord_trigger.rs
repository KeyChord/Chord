use super::Key;
use regex::Regex;
use serde::ser::{Serialize, SerializeStruct, Serializer};
use std::cell::OnceCell;

#[derive(Debug, Clone)]
pub enum ChordTrigger {
    Keys(Vec<Key>),
    Pattern(Regex),
}

/// Typed keys as every trigger is compared with them. The text patterns match is written once
/// for all of them, because each key is compared with every chord in scope.
pub(crate) struct TypedKeys<'a> {
    keys: &'a [Key],
    is_meta: bool,
    sequence: OnceCell<Option<String>>,
}

impl<'a> TypedKeys<'a> {
    pub fn new(keys: &'a [Key]) -> Self {
        Self {
            keys,
            is_meta: keys
                .first()
                .is_some_and(|key| key.to_sequence_char() == Some('0')),
            sequence: OnceCell::new(),
        }
    }

    fn sequence(&self) -> Option<&str> {
        self.sequence
            .get_or_init(|| Key::serialize_sequence(self.keys))
            .as_deref()
    }
}

impl ChordTrigger {
    pub fn matches(&self, keys: &[Key]) -> bool {
        self.matches_typed(&TypedKeys::new(keys), false)
    }

    pub(crate) fn matches_typed(&self, typed: &TypedKeys, core: bool) -> bool {
        // Even broad user regexes cannot claim the meta namespace or a repeat count.
        if !core && typed.is_meta {
            return false;
        }
        match self {
            ChordTrigger::Keys(trigger_keys) => trigger_keys == typed.keys,
            ChordTrigger::Pattern(regex) => typed
                .sequence()
                .is_some_and(|sequence| regex.is_match(sequence)),
        }
    }
}

impl Serialize for ChordTrigger {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        match self {
            ChordTrigger::Keys(keys) => {
                let mut s = serializer.serialize_struct("ChordTrigger", 1)?;
                s.serialize_field("keys", keys)?;
                s.end()
            }
            ChordTrigger::Pattern(regex) => {
                let mut s = serializer.serialize_struct("ChordTrigger", 1)?;
                s.serialize_field("regex", regex.as_str())?;
                s.end()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The field names are the TypeScript type declared on `Chord::trigger`.
    #[test]
    fn a_pattern_serializes_as_its_declared_typescript_type() {
        let trigger = ChordTrigger::Pattern(Regex::new(r"\A0h(\d+)\z").unwrap());
        assert_eq!(
            serde_json::to_value(trigger).unwrap(),
            serde_json::json!({ "regex": r"\A0h(\d+)\z" })
        );
    }
}

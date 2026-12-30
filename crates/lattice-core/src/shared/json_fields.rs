//! Reading a few fields of a long JSON object without building the rest.
//!
//! A saved answer's `metadata` carries every passage the answer was given, and
//! most readers of a conversation want one short field of it.

use std::fmt;

use serde::de::{Deserializer as _, IgnoredAny, MapAccess, Visitor};
use serde_json::{Map, Value};

/// An object of the fields of `json` that are called one of `names`.
///
/// The other fields are skipped, and reading stops once every distinct name is
/// found (first occurrence wins on duplicate keys), so a field near the front
/// costs the same however long the object is. Empty when `json` holds none of
/// them, or is no JSON object.
pub fn fields_of(json: &str, names: &[&str]) -> Value {
    let wanted = names
        .iter()
        .enumerate()
        .filter(|(i, name)| names.iter().take(*i).all(|seen| seen != *name))
        .count();
    let mut found = Map::new();
    let mut de = serde_json::Deserializer::from_str(json);
    let read = de.deserialize_map(Named {
        names,
        wanted,
        found: &mut found,
    });
    let malformed = if read.is_err() {
        // Stopping early is an error to the reader, which expects the object's end.
        found.len() < wanted
    } else {
        de.end().is_err()
    };
    if malformed {
        found.clear();
    }
    Value::Object(found)
}

struct Named<'a> {
    names: &'a [&'a str],
    wanted: usize,
    found: &'a mut Map<String, Value>,
}

impl<'de> Visitor<'de> for Named<'_> {
    type Value = ();

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a JSON object")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut object: A) -> Result<(), A::Error> {
        while self.found.len() < self.wanted {
            let Some(name) = object.next_key::<String>()? else {
                break;
            };
            if self.names.contains(&name.as_str()) && !self.found.contains_key(&name) {
                self.found.insert(name, object.next_value()?);
            } else {
                object.next_value::<IgnoredAny>()?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_the_named_fields_are_read() {
        let saved = json!({
            "references": [{"start": 1}],
            "sources": [{"content": "a \"quoted\" passage", "score": 0.5}],
            "turn": {"steps": [{}, null, true]},
        })
        .to_string();

        assert_eq!(
            fields_of(&saved, &["turn", "references", "images"]),
            json!({"references": [{"start": 1}], "turn": {"steps": [{}, null, true]}})
        );
        assert_eq!(fields_of(&saved, &["images"]), json!({}));
    }

    #[test]
    fn nothing_after_the_last_named_field_is_read() {
        let cut_short = r#"{"references": [], "sources": [{"content": "#;

        assert_eq!(
            fields_of(cut_short, &["references"]),
            json!({"references": []})
        );
        assert_eq!(fields_of(cut_short, &["references", "turn"]), json!({}));
    }

    #[test]
    fn what_is_no_object_has_no_fields() {
        for json in ["", "null", "[1]", "\"references\"", "not json"] {
            assert_eq!(fields_of(json, &["references"]), json!({}), "{json}");
        }
    }

    #[test]
    fn duplicate_and_empty_name_lists_still_stop_early() {
        let cut_short = r#"{"references": [], "sources": [{"content": "#;

        assert_eq!(
            fields_of(cut_short, &["references", "references"]),
            json!({"references": []})
        );
        assert_eq!(fields_of(cut_short, &[]), json!({}));
    }

    #[test]
    fn first_occurrence_wins_on_duplicate_keys_even_when_waiting_for_other_fields() {
        let with_other = r#"{"a": 1, "a": 2, "b": 3}"#;
        let without_other = r#"{"a": 1, "a": 2}"#;

        assert_eq!(fields_of(with_other, &["a", "b"]), json!({"a": 1, "b": 3}));
        assert_eq!(fields_of(without_other, &["a", "b"]), json!({"a": 1}));
    }

    #[test]
    fn trailing_tokens_after_object_are_rejected() {
        let trailing = r#"{"a": 1} trailing"#;

        assert_eq!(fields_of(trailing, &["a"]), json!({}));
        assert_eq!(fields_of(trailing, &["a", "b"]), json!({}));
        assert_eq!(fields_of("{\"a\": 1}  \n", &["a", "b"]), json!({"a": 1}));
    }
}

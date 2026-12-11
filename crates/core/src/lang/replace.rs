use std::collections::{BTreeMap, HashMap};
use std::fmt::Display;

use serde_json::{Map, Value};

/// Values for the placeholders of a translation, such as `:name` in `"Welcome, :name"`.
///
/// Pass `()` for none, a list of pairs such as `[("name", "Taylor")]`, a map, or the view data
/// that `laravel::view::data!` builds when the values have different types, as in
/// `data! { name => user.name, count => 3 }`.
pub trait Replacements {
    /// The placeholder names, without their colons, and their values.
    fn into_replacements(self) -> Vec<(String, String)>;
}

impl Replacements for () {
    fn into_replacements(self) -> Vec<(String, String)> {
        Vec::new()
    }
}

impl<K: AsRef<str>, V: Display, const N: usize> Replacements for [(K, V); N] {
    fn into_replacements(self) -> Vec<(String, String)> {
        pairs(self)
    }
}

impl<K: AsRef<str>, V: Display> Replacements for &[(K, V)] {
    fn into_replacements(self) -> Vec<(String, String)> {
        self.iter()
            .map(|(name, value)| (name.as_ref().to_owned(), value.to_string()))
            .collect()
    }
}

impl<K: AsRef<str>, V: Display> Replacements for Vec<(K, V)> {
    fn into_replacements(self) -> Vec<(String, String)> {
        pairs(self)
    }
}

impl<K: AsRef<str>, V: Display, S> Replacements for HashMap<K, V, S> {
    fn into_replacements(self) -> Vec<(String, String)> {
        pairs(self)
    }
}

impl<K: AsRef<str>, V: Display> Replacements for BTreeMap<K, V> {
    fn into_replacements(self) -> Vec<(String, String)> {
        pairs(self)
    }
}

impl Replacements for Map<String, Value> {
    fn into_replacements(self) -> Vec<(String, String)> {
        self.into_iter().map(|(name, value)| (name, text(&value))).collect()
    }
}

fn pairs<K: AsRef<str>, V: Display>(pairs: impl IntoIterator<Item = (K, V)>) -> Vec<(String, String)> {
    pairs
        .into_iter()
        .map(|(name, value)| (name.as_ref().to_owned(), value.to_string()))
        .collect()
}

/// A JSON value as placeholder text: a string without its quotes, and `null` as nothing.
pub(crate) fn text(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

/// Fills the placeholders in `line`, as Laravel does: `:name` takes the value as given, `:Name`
/// the value with its first letter capitalized, and `:NAME` the value in capitals. Where
/// placeholders overlap, such as `:name` and `:names`, the longest one wins.
pub(crate) fn make_replacements(line: &str, replacements: &[(String, String)]) -> String {
    if replacements.is_empty() || !line.contains(':') {
        return line.to_owned();
    }

    let mut placeholders: Vec<(String, String)> = Vec::with_capacity(replacements.len() * 3);
    let mut insert = |placeholder: String, value: String| match placeholders
        .iter_mut()
        .find(|(existing, _)| *existing == placeholder)
    {
        Some(entry) => entry.1 = value,
        None => placeholders.push((placeholder, value)),
    };
    for (name, value) in replacements {
        insert(format!(":{}", upper_first(name)), upper_first(value));
        insert(format!(":{}", name.to_uppercase()), value.to_uppercase());
        insert(format!(":{name}"), value.clone());
    }
    placeholders.sort_by_key(|(placeholder, _)| std::cmp::Reverse(placeholder.len()));

    let mut output = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(start) = rest.find(':') {
        output.push_str(&rest[..start]);
        rest = &rest[start..];
        match placeholders
            .iter()
            .find(|(placeholder, _)| rest.starts_with(placeholder.as_str()))
        {
            Some((placeholder, value)) => {
                output.push_str(value);
                rest = &rest[placeholder.len()..];
            }
            None => {
                output.push(':');
                rest = &rest[1..];
            }
        }
    }
    output.push_str(rest);
    output
}

fn upper_first(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().collect::<String>() + chars.as_str()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn replace(line: &str, replacements: impl Replacements) -> String {
        make_replacements(line, &replacements.into_replacements())
    }

    #[test]
    fn placeholders_take_their_values_in_three_cases() {
        assert_eq!(
            replace(":name, :Name, :NAME", [("name", "taylor otwell")]),
            "taylor otwell, Taylor otwell, TAYLOR OTWELL"
        );
    }

    #[test]
    fn the_longest_placeholder_wins() {
        assert_eq!(
            replace(":name and :names", [("name", "one"), ("names", "many")]),
            "one and many"
        );
        assert_eq!(replace(":names", [("name", "Ada")]), "Adas");
    }

    #[test]
    fn unknown_placeholders_and_lone_colons_stay() {
        assert_eq!(replace("At 10:30, :missing", [("name", "Ada")]), "At 10:30, :missing");
        assert_eq!(replace("ends with :", [("name", "Ada")]), "ends with :");
    }

    #[test]
    fn values_are_inserted_as_written() {
        assert_eq!(replace(":a :b", [("a", ":b"), ("b", "B")]), ":b B");
    }

    #[test]
    fn json_values_read_as_text() {
        let map: Map<String, Value> = serde_json::from_str(r#"{"name":"Ada","count":3,"none":null}"#).unwrap();

        assert_eq!(replace(":name has :count, :none.", map), "Ada has 3, .");
    }

    #[test]
    fn multibyte_values_capitalize() {
        assert_eq!(replace(":City", [("city", "évian")]), "Évian");
    }
}

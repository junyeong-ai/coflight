use std::borrow::Cow;
use std::collections::BTreeMap;
use std::fmt;

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_path_to_error::{Path, Segment};

/// A rule a document breaks, as Coflight reads its format.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Problem {
    /// The rule, by a code that does not change.
    pub rule: Rule,
    /// The entries of the document's list the rule is broken in, in the list's order: the entry for
    /// a rule about one, and every entry that gives the key for a key listed more than once. Empty
    /// when the rule is about no entry, such as the document's version or syntax, and always for
    /// `coflight.toml`, which has no list of entries.
    pub entries: Vec<Entry>,
    /// Where the rule is broken, as JSON Pointers into the document, in its order: the value that
    /// breaks it, or each value for a rule broken by several, such as a key listed more than once.
    /// For `shape`, the innermost value Coflight could tell, which can be the entry holding the
    /// field. Empty when the document is not UTF-8, JSON or TOML at all; `message` then says where
    /// reading stopped.
    pub pointers: Vec<Pointer>,
    /// The rule as a sentence, the line `coflight validate` prints for it.
    pub message: String,
}

/// A rule of the formats Coflight reads from a repository.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Rule {
    /// The document is not UTF-8. Only `coflight.toml` is held to it: what a command prints is read
    /// with each invalid byte replaced.
    NotUtf8,
    /// The document is not JSON, or not TOML, at all.
    Syntax,
    /// A field is unknown or missing, or holds a value of the wrong type or one its type refuses.
    /// Reading stops at the first, so it is told alone.
    Shape,
    /// `version` is absent or not an integer.
    MissingVersion,
    /// `version` is one this Coflight does not read.
    UnsupportedVersion,
    /// A value that names one thing is listed more than once, such as a roadmap item's key.
    Repeated,
    /// Text that may hold no whitespace is empty or holds some, such as a key or a scope.
    EmptyOrWhitespace,
    /// Text that must be one line is blank or more than one line, such as a title.
    BlankOrMultiline,
    /// Text that names something begins or ends with whitespace, which Multica drops from a label's
    /// name, such as an area.
    SurroundingWhitespace,
    /// A URL is not an `http` or `https` one.
    NotHttpUrl,
    /// A list that needs an entry has none.
    EmptyList,
    /// A number is below the least it may be, such as a review round of 0.
    BelowMinimum,
    /// A planned scope begins with none of the prefixes `[scopes]` declares in the `coflight.toml`
    /// of the working tree.
    OutsidePrefixes,
}

/// An entry of the list a document holds: a roadmap item, or a branch fact.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Entry {
    /// Its place in the list, counted from 0.
    pub index: usize,
    /// Its key as the document gives it, a roadmap item's `key` or a branch fact's `branch`, or
    /// null when the entry gives none as text, as one of the wrong shape may not.
    pub key: Option<String>,
}

/// A JSON Pointer (RFC 6901) into a document, such as `/items/2/title`. The empty pointer is the
/// whole document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Pointer(String);

impl Problem {
    /// `rule` broken at `pointers`, in no entry.
    #[must_use]
    pub fn of(rule: Rule, pointers: Vec<Pointer>, message: String) -> Self {
        Self {
            rule,
            entries: Vec::new(),
            pointers,
            message,
        }
    }

    /// The rule a document breaks when its `version` is absent or one this Coflight does not read.
    pub(crate) fn of_version(rule: Rule, message: String) -> Self {
        Self::of(rule, vec![Pointer::root().field("version")], message)
    }
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl Entry {
    /// `rule` broken in this entry at `pointers`.
    #[must_use]
    pub fn problem(&self, rule: Rule, pointers: Vec<Pointer>, message: String) -> Problem {
        Problem {
            rule,
            entries: vec![self.clone()],
            pointers,
            message,
        }
    }
}

impl Pointer {
    /// The whole document.
    #[must_use]
    pub fn root() -> Self {
        Self(String::new())
    }

    /// The value of the field `name` of the object this one points at.
    #[must_use]
    pub fn field(&self, name: &str) -> Self {
        Self(format!(
            "{}/{}",
            self.0,
            name.replace('~', "~0").replace('/', "~1")
        ))
    }

    /// The value at `index` of the array this one points at.
    #[must_use]
    pub fn index(&self, index: usize) -> Self {
        Self(format!("{}/{index}", self.0))
    }

    /// The pointer as text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The value `path` leads to, as deep as it names: a part it cannot name ends it there.
    pub(crate) fn of_path(path: &Path) -> Self {
        let mut pointer = Self::root();
        for segment in path {
            pointer = match segment {
                Segment::Seq { index } => pointer.index(*index),
                Segment::Map { key } => pointer.field(key),
                Segment::Enum { variant } => pointer.field(variant),
                Segment::Unknown => break,
            };
        }
        pointer
    }
}

impl JsonSchema for Pointer {
    fn schema_name() -> Cow<'static, str> {
        "Pointer".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "type": "string",
            "format": "json-pointer",
            "description": "A JSON Pointer (RFC 6901) into the document, such as `/items/2/title`. The empty pointer is the whole document."
        })
    }
}

/// The lines `problems` say, one to each.
pub(crate) fn lines(problems: &[Problem]) -> String {
    problems
        .iter()
        .map(|problem| problem.message.as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

/// Where each key a list gives is given, by the places of its entries.
pub(crate) struct Repeats<'a>(BTreeMap<&'a str, Vec<usize>>);

impl<'a> Repeats<'a> {
    /// The places of `keys`, the key of each entry in the list's order.
    pub(crate) fn of(keys: impl IntoIterator<Item = &'a str>) -> Self {
        let mut places: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
        for (index, key) in keys.into_iter().enumerate() {
            places.entry(key).or_default().push(index);
        }
        Self(places)
    }

    /// Every place `key` is given, when the entry at `index` gives it the second time, where a
    /// reader meets the repeat; `None` otherwise, so that each repeated key is told once.
    pub(crate) fn at_second(&self, key: &str, index: usize) -> Option<&[usize]> {
        self.0
            .get(key)
            .filter(|places| places.get(1) == Some(&index))
            .map(Vec::as_slice)
    }
}

/// The list a JSON format holds its entries in, and the field of an entry that holds its key.
pub(crate) struct Keyed {
    /// The list's field in the document.
    pub(crate) list: &'static str,
    /// The field of an entry that keys it.
    pub(crate) key: &'static str,
}

/// Why a document is not JSON of its format's shape.
#[derive(Debug, thiserror::Error)]
pub enum JsonError {
    /// It is not JSON. The message says where reading stopped.
    #[error("{cause}")]
    Syntax {
        /// What was found.
        cause: serde_json::Error,
    },
    /// It is JSON, but a field is unknown or missing, or holds a value of the wrong type. The message
    /// says where, by line and column.
    #[error("{cause}")]
    Shape {
        /// What was found.
        cause: serde_json::Error,
        /// The innermost value it was found in.
        pointer: Pointer,
        /// The entry of the document's list that holds that value, if one does.
        entry: Option<Entry>,
    },
}

impl JsonError {
    /// The rule it breaks.
    #[must_use]
    pub fn problem(&self) -> Problem {
        match self {
            Self::Syntax { cause } => Problem::of(Rule::Syntax, Vec::new(), cause.to_string()),
            Self::Shape {
                cause,
                pointer,
                entry,
            } => Problem {
                rule: Rule::Shape,
                entries: entry.iter().cloned().collect(),
                pointers: vec![pointer.clone()],
                message: cause.to_string(),
            },
        }
    }
}

/// `text` read as `T`, as `serde_json::from_str` reads it, or where it is not JSON of `T`'s shape,
/// with the entry of `keyed`'s list that holds that place.
pub(crate) fn from_json<T: DeserializeOwned>(text: &str, keyed: &Keyed) -> Result<T, JsonError> {
    let mut deserializer = serde_json::Deserializer::from_str(text);
    let read = match serde_path_to_error::deserialize(&mut deserializer) {
        Ok(read) => read,
        Err(error) => {
            let pointer = Pointer::of_path(error.path());
            let entry = match error.path().iter().take(2).collect::<Vec<_>>()[..] {
                [Segment::Map { key }, Segment::Seq { index }] if key == keyed.list => {
                    Some(Entry {
                        index: *index,
                        key: key_at(text, keyed, *index),
                    })
                }
                _ => None,
            };
            let cause = error.into_inner();
            return Err(if cause.is_data() {
                JsonError::Shape {
                    cause,
                    pointer,
                    entry,
                }
            } else {
                JsonError::Syntax { cause }
            });
        }
    };
    deserializer
        .end()
        .map_err(|cause| JsonError::Syntax { cause })?;
    Ok(read)
}

/// The key the entry at `index` of `keyed`'s list gives as text, in `text`, which is JSON.
fn key_at(text: &str, keyed: &Keyed, index: usize) -> Option<String> {
    let document: serde_json::Value = serde_json::from_str(text).ok()?;
    document
        .get(keyed.list)?
        .get(index)?
        .get(keyed.key)?
        .as_str()
        .map(str::to_owned)
}

/// Whether `text` is text without whitespace.
pub(crate) fn is_word(text: &str) -> bool {
    !text.is_empty() && !text.contains(char::is_whitespace)
}

/// Whether `text` is one line that is not blank.
pub(crate) fn is_line(text: &str) -> bool {
    !text.trim().is_empty() && !text.contains(['\r', '\n'])
}

/// Whether `text` is an `http` or `https` URL without whitespace.
pub(crate) fn is_http_url(text: &str) -> bool {
    text.strip_prefix("https://")
        .or_else(|| text.strip_prefix("http://"))
        .is_some_and(is_word)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pointer_escapes_what_rfc_6901_escapes() {
        assert_eq!(
            Pointer::root().field("a/b").field("c~d").index(0).as_str(),
            "/a~1b/c~0d/0"
        );
        assert_eq!(Pointer::root().as_str(), "");
    }
}

//! Properties as they come over the bus.

use std::collections::HashMap;

use zbus::zvariant::{OwnedValue, Value};

pub type Properties = HashMap<String, OwnedValue>;

/// `None` for an empty text as well.
pub fn text(properties: &Properties, name: &str) -> Option<String> {
    match &**properties.get(name)? {
        Value::Str(text) => Some(text.to_string()),
        Value::ObjectPath(path) => Some(path.to_string()),
        _ => None,
    }
    .filter(|text| !text.is_empty())
}

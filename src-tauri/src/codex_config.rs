//! The MCP servers, plugins and marketplaces in a Codex `config.toml`.

use serde_json::{Map, Value};
use std::path::Path;
use toml_edit::{Array, DocumentMut, InlineTable, Item, Table, TableLike};

/// The tables that are synced, by the prefix their entries get.
pub const TABLES: [(&str, &str); 3] = [
    ("codex-mcp", "mcp_servers"),
    ("codex-plugin", "plugins"),
    ("codex-market", "marketplaces"),
];

/// What Codex records about its own copy of a marketplace.
const OWN_NOTES: [&str; 2] = ["last_updated", "last_revision"];

pub struct Entry {
    pub prefix: &'static str,
    pub name: String,
    pub value: Value,
    /// Why it stays on this computer.
    pub stays: Option<&'static str>,
}

fn value(item: &toml_edit::Value) -> Value {
    use toml_edit::Value as Toml;
    match item {
        Toml::String(s) => Value::from(s.value().as_str()),
        Toml::Integer(i) => Value::from(*i.value()),
        Toml::Float(f) => Value::from(*f.value()),
        Toml::Boolean(b) => Value::from(*b.value()),
        Toml::Datetime(d) => Value::from(d.value().to_string()),
        Toml::Array(a) => a.iter().map(value).collect(),
        Toml::InlineTable(t) => {
            Value::Object(t.iter().map(|(k, v)| (k.to_string(), value(v))).collect())
        }
    }
}

fn item(item: &Item) -> Value {
    match item {
        Item::Value(v) => value(v),
        Item::Table(t) => object(t),
        Item::ArrayOfTables(a) => a.iter().map(|t| object(t)).collect(),
        Item::None => Value::Null,
    }
}

fn object(table: &dyn TableLike) -> Value {
    Value::Object(
        table
            .iter()
            .map(|(k, v)| (k.to_string(), item(v)))
            .collect(),
    )
}

fn local(market: Option<&Value>) -> bool {
    market.is_some_and(|m| m["source_type"] == "local")
}

fn stays(prefix: &str, name: &str, value: &Value, all: &Value) -> Option<&'static str> {
    let env = &value["env"];
    match prefix {
        "codex-mcp" => (!env["CODEX_CLI_PATH"].is_null() || !env["CODEX_HOME"].is_null())
            .then_some("set up by the Codex app"),
        "codex-market" => local(Some(value)).then_some("a folder on this computer"),
        _ => name
            .rsplit_once('@')
            .is_some_and(|(_, market)| local(all["marketplaces"].get(market)))
            .then_some("comes with the Codex app"),
    }
}

/// The whole config, empty without a file; `None` if it cannot be read as TOML.
pub fn read(path: &Path) -> Option<Value> {
    match std::fs::read_to_string(path) {
        Ok(text) => {
            let document: DocumentMut = text.trim_start_matches('\u{feff}').parse().ok()?;
            Some(object(document.as_table()))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(Value::Object(Map::new())),
        Err(_) => None,
    }
}

/// The entries of the synced tables; `None` if the file cannot be read as TOML.
pub fn entries(path: &Path) -> Option<Vec<Entry>> {
    let all = read(path)?;
    let mut out = Vec::new();
    for (prefix, table) in TABLES {
        for (name, found) in all[table].as_object().into_iter().flatten() {
            if prefix == "codex-mcp" && name == "shellrunner" {
                continue;
            }
            let mut value = found.clone();
            let stays = stays(prefix, name, &value, &all);
            if prefix == "codex-market" {
                if let Some(map) = value.as_object_mut() {
                    OWN_NOTES.iter().for_each(|n| drop(map.remove(*n)));
                }
            }
            out.push(Entry {
                prefix,
                name: name.clone(),
                value,
                stays,
            });
        }
    }
    Some(out)
}

fn toml_value(json: &Value) -> Option<toml_edit::Value> {
    Some(match json {
        Value::Null => return None,
        Value::Bool(b) => (*b).into(),
        Value::Number(n) => match n.as_i64() {
            Some(i) => i.into(),
            None => n.as_f64()?.into(),
        },
        Value::String(s) => s.as_str().into(),
        Value::Array(list) => list.iter().filter_map(toml_value).collect::<Array>().into(),
        Value::Object(map) => map
            .iter()
            .filter_map(|(k, v)| Some((k.as_str(), toml_value(v)?)))
            .collect::<InlineTable>()
            .into(),
    })
}

fn toml_table(map: &Map<String, Value>) -> Table {
    let mut table = Table::new();
    let (nested, plain): (Vec<_>, Vec<_>) = map.iter().partition(|(_, v)| v.is_object());
    for (key, v) in plain {
        if let Some(v) = toml_value(v) {
            table.insert(key, Item::Value(v));
        }
    }
    for (key, v) in nested {
        if let Value::Object(map) = v {
            table.insert(key, Item::Table(toml_table(map)));
        }
    }
    table
}

/// The text of a config with one entry set, or removed, and everything else as
/// it was.
pub fn with(text: &str, table: &str, name: &str, value: Option<&Value>) -> Result<String, String> {
    let mut document: DocumentMut = text
        .trim_start_matches('\u{feff}')
        .parse()
        .map_err(|_| "config.toml cannot be read".to_string())?;
    let parent = document.entry(table).or_insert_with(|| {
        let mut new = Table::new();
        new.set_implicit(true);
        Item::Table(new)
    });
    let parent = parent
        .as_table_mut()
        .ok_or_else(|| format!("{table} in config.toml is not a table"))?;
    match value {
        Some(Value::Object(map)) => {
            let mut entry = toml_table(map);
            if let Some(old) = parent.get(name).and_then(Item::as_table) {
                *entry.decor_mut() = old.decor().clone();
                for note in OWN_NOTES {
                    if let Some(kept) = old.get(note) {
                        entry.insert(note, kept.clone());
                    }
                }
            }
            parent.insert(name, Item::Table(entry));
        }
        Some(_) => return Err("it is not a table".into()),
        None => drop(parent.remove(name)),
    }
    let mut out = document.to_string();
    if text.contains("\r\n") {
        out = out.replace("\r\n", "\n").replace('\n', "\r\n");
    }
    if text.starts_with('\u{feff}') {
        out.insert(0, '\u{feff}');
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn windows_line_ends_and_the_byte_order_mark_stay() {
        let text = "\u{feff}# notes\r\nmodel = \"a\"\r\n\r\n[tui]\r\ntheme = \"x\"\r\n";
        let value = json!({"command": "npx"});
        let new = with(text, "mcp_servers", "docs", Some(&value)).unwrap();
        assert!(new.starts_with(text), "{new:?}");
        assert!(!new.replace("\r\n", "").contains('\n'), "{new:?}");
        assert_eq!(
            with(&new, "mcp_servers", "docs", Some(&value)).unwrap(),
            new
        );
    }
}

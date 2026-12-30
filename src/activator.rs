use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use serde::Serialize;

/// Reads and writes `modules_statuses.json`, like nwidart's `FileActivator`.
///
/// A module missing from the file, or a missing file, counts as enabled. A file that can't be read
/// or parsed is an error, so a damaged one never enables the modules it was keeping off.
#[derive(Debug, Clone, Default)]
pub struct Statuses(BTreeMap<String, bool>);

impl Statuses {
    pub fn read(path: impl AsRef<Path>) -> laravel::Result<Self> {
        let path = path.as_ref();
        let unreadable = |error: String| {
            laravel::Error::msg(format!(
                "Could not read module statuses from `{}`: {error}",
                path.display()
            ))
        };

        let json = match fs::read_to_string(path) {
            Ok(json) => json,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) => return Err(unreadable(error.to_string())),
        };

        serde_json::from_str(&json)
            .map(Self)
            .map_err(|error| unreadable(error.to_string()))
    }

    pub fn write(&self, path: impl AsRef<Path>) -> laravel::Result<()> {
        // Four-space indentation matches the frontend formatter's style for JSON files.
        let mut json = Vec::new();
        let formatter = serde_json::ser::PrettyFormatter::with_indent(b"    ");
        self.0
            .serialize(&mut serde_json::Serializer::with_formatter(&mut json, formatter))?;
        json.push(b'\n');
        fs::write(path, json)?;
        Ok(())
    }

    pub fn is_enabled(&self, module: &str) -> bool {
        self.0.get(module).copied().unwrap_or(true)
    }

    pub fn set(&mut self, module: &str, enabled: bool) {
        self.0.insert(module.to_owned(), enabled);
    }

    pub fn remove(&mut self, module: &str) {
        self.0.remove(module);
    }
}

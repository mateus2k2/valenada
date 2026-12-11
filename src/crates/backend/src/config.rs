//! The JSON configuration file: defaults, loading, persistence and change
//! notifications.

use crate::{log_error, log_info, tools};
use serde_json::{Map, Value as Json};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};

const DEFAULT_SETTINGS: &str = include_str!("../res/default_config.json");

type Listener = Arc<dyn Fn(&str) + Send + Sync>;

pub struct Configuration {
    settings: RwLock<Map<String, Json>>,
    pub location: PathBuf,
    listeners: Mutex<Vec<Listener>>,
}

fn defaults() -> Map<String, Json> {
    match serde_json::from_str(DEFAULT_SETTINGS) {
        Ok(Json::Object(m)) => m,
        // INFALLIBLE: the default configuration is a JSON object compiled into the binary.
        _ => unreachable!("default_config.json is a JSON object"),
    }
}

/// Recursively merges `source` into `target`: objects merge key by key,
/// everything else (arrays included) replaces.
fn nested_assign(target: &mut Map<String, Json>, source: &Map<String, Json>) {
    for (k, v) in source {
        match (target.get_mut(k), v) {
            (Some(Json::Object(t)), Json::Object(s)) => nested_assign(t, s),
            _ => {
                target.insert(k.clone(), v.clone());
            }
        }
    }
}

/// Checks that every key present in both has the same JSON type as the default.
fn validate(defaults: &Map<String, Json>, parsed: &Map<String, Json>) -> Result<(), String> {
    for (k, v) in parsed {
        if let Some(d) = defaults.get(k) {
            match (d, v) {
                (Json::Object(dm), Json::Object(pm)) => {
                    // Free-form maps (timers, implementationSpecificConfig) default to `{}`.
                    if !dm.is_empty() {
                        validate(dm, pm)?;
                    }
                }
                (Json::Bool(_), Json::Bool(_))
                | (Json::Number(_), Json::Number(_))
                | (Json::String(_), Json::String(_))
                | (Json::Array(_), Json::Array(_)) => {}
                _ => return Err(format!("invalid type for \"{k}\"")),
            }
        }
    }
    Ok(())
}

impl Configuration {
    /// Loads the configuration from `VALETUDO_CONFIG_PATH` (or the temp dir).
    pub fn from_env() -> Self {
        let location = std::env::var(tools::env::CONFIG_PATH)
            .map(PathBuf::from)
            .unwrap_or_else(|_| std::env::temp_dir().join("valetudo_config.json"));
        Self::load(location)
    }

    pub fn load(location: PathBuf) -> Self {
        let config = Self {
            settings: RwLock::new(defaults()),
            location,
            listeners: Mutex::new(Vec::new()),
        };
        config.load_config();
        config
    }

    pub fn get(&self, key: &str) -> Json {
        self.settings
            .read()
            .unwrap()
            .get(key)
            .cloned()
            .unwrap_or(Json::Null)
    }

    /// Reads a nested value by path, e.g. `["webserver", "port"]`.
    pub fn get_path(&self, path: &[&str]) -> Json {
        let settings = self.settings.read().unwrap();
        let mut cur = settings.get(path[0]);
        for p in &path[1..] {
            cur = cur.and_then(|v| v.get(p));
        }
        cur.cloned().unwrap_or(Json::Null)
    }

    pub fn get_all(&self) -> Map<String, Json> {
        self.settings.read().unwrap().clone()
    }

    pub fn set(&self, key: &str, value: Json) {
        self.settings
            .write()
            .unwrap()
            .insert(key.to_string(), value);
        self.persist();
        self.emit(key);
    }

    pub fn on_update(&self, listener: impl Fn(&str) + Send + Sync + 'static) {
        self.listeners.lock().unwrap().push(Arc::new(listener));
    }

    fn emit(&self, key: &str) {
        let listeners: Vec<Listener> = self.listeners.lock().unwrap().clone();
        for l in listeners {
            l(key);
        }
    }

    fn serialized(&self) -> String {
        // INFALLIBLE: a map of JSON values always serializes.
        serde_json::to_string_pretty(&*self.settings.read().unwrap()).unwrap_or_default()
    }

    pub fn persist(&self) {
        if let Err(e) = std::fs::write(&self.location, self.serialized()) {
            log_error!("Error while persisting configuration {e}");
        }
    }

    fn try_read(&self, text: &str) -> Result<(), String> {
        let mut parsed = match serde_json::from_str::<Json>(text) {
            Ok(Json::Object(m)) => m,
            Ok(_) => return Err("Schema Validation Error".into()),
            Err(e) => return Err(e.to_string()),
        };
        let version = tools::valetudo_version();
        if parsed.get("_version").and_then(Json::as_str) != Some(version) {
            log_info!(
                "Migrating config from {} to {version}",
                parsed
                    .get("_version")
                    .and_then(Json::as_str)
                    .unwrap_or("undefined")
            );
            if let Some(Json::Object(mqtt)) = parsed.get_mut("mqtt") {
                mqtt.remove("interfaces");
                if let Some(Json::Object(c)) = mqtt.get_mut("customizations") {
                    c.remove("provideMapData");
                }
            }
            parsed.insert("_version".into(), version.into());
        }
        let defaults = defaults();
        if let Err(e) = validate(&defaults, &parsed) {
            log_error!("Error while validating configuration file: {e}");
            return Err("Schema Validation Error".into());
        }
        // Unknown top-level keys are dropped, as the original's schema does.
        parsed.retain(|k, _| defaults.contains_key(k));
        nested_assign(&mut self.settings.write().unwrap(), &parsed);
        Ok(())
    }

    fn load_config(&self) {
        let loc = self.location.display().to_string();
        if self.location.exists() {
            log_info!("Loading configuration file: {loc}");
            let text = std::fs::read_to_string(&self.location).unwrap_or_default();
            match self.try_read(&text) {
                Ok(()) => {
                    if self.serialized() != text {
                        log_info!(
                            "Schema changes were applied to the configuration file at: {loc}"
                        );
                        self.persist();
                    }
                }
                Err(e) => {
                    log_error!("Invalid configuration file: {e}");
                    log_info!("Writing new configuration file using defaults");
                    let backup = format!("{loc}.backup");
                    match std::fs::rename(&self.location, &backup) {
                        Ok(()) => log_info!("Backup moved to {backup}"),
                        Err(e) => log_info!("Failed to move backup {e}"),
                    }
                    *self.settings.write().unwrap() = defaults();
                    self.settings
                        .write()
                        .unwrap()
                        .insert("_version".into(), tools::valetudo_version().into());
                    self.persist();
                }
            }
        } else {
            log_info!("No configuration file present. Creating one at: {loc}");
            if let Some(dir) = self.location.parent().filter(|d| !d.as_os_str().is_empty()) {
                let _ = std::fs::create_dir_all(dir);
            }
            self.persist();
        }
    }

    /// Restores the defaults, keeping the robot section.
    pub fn reset(&self) {
        log_info!("Restoring config to default settings.");
        let keys: Vec<String> = {
            let mut settings = self.settings.write().unwrap();
            let robot = settings.get("robot").cloned();
            *settings = defaults();
            if let Some(robot) = robot {
                settings.insert("robot".into(), robot);
            }
            settings.keys().cloned().collect()
        };
        self.persist();
        for k in keys {
            self.emit(&k);
        }
    }

    pub fn location(&self) -> &Path {
        &self.location
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn temp(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("valetudo-rs-test-{}-{name}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        dir.join("config.json")
    }

    #[test]
    fn creates_merges_and_persists() {
        let path = temp("merge");
        let _ = std::fs::remove_file(&path);
        let c = Configuration::load(path.clone());
        assert_eq!(c.get("embedded"), json!(true));
        std::fs::write(
            &path,
            r#"{"embedded": false, "webserver": {"port": 8080}, "bogus": 1}"#,
        )
        .unwrap();
        let c = Configuration::load(path.clone());
        assert_eq!(c.get("embedded"), json!(false));
        assert_eq!(c.get_path(&["webserver", "port"]), json!(8080));
        assert_eq!(
            c.get_path(&["webserver", "basicAuth", "username"]),
            json!("valetudo")
        );
        assert_eq!(c.get("bogus"), Json::Null);
        assert_eq!(c.get("_version"), json!(tools::valetudo_version()));
        let on_disk: Json = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(on_disk["webserver"]["port"], json!(8080));
    }

    #[test]
    fn invalid_file_is_backed_up() {
        let path = temp("invalid");
        std::fs::write(&path, r#"{"embedded": "yes"}"#).unwrap();
        let c = Configuration::load(path.clone());
        assert_eq!(c.get("embedded"), json!(true));
        assert!(path.with_extension("json.backup").exists());
    }

    #[test]
    fn reset_keeps_robot_and_notifies() {
        let path = temp("reset");
        let _ = std::fs::remove_file(&path);
        let c = Configuration::load(path);
        c.set(
            "robot",
            json!({"implementation": "MockValetudoRobot", "implementationSpecificConfig": {}}),
        );
        c.set("logLevel", json!("debug"));
        let seen = Arc::new(Mutex::new(Vec::new()));
        let s = seen.clone();
        c.on_update(move |k| s.lock().unwrap().push(k.to_string()));
        c.reset();
        assert_eq!(c.get("logLevel"), json!("info"));
        assert_eq!(
            c.get_path(&["robot", "implementation"]),
            json!("MockValetudoRobot")
        );
        assert!(seen.lock().unwrap().contains(&"mqtt".to_string()));
    }
}

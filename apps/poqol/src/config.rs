use std::fs;
use std::path::{Path, PathBuf};

use anyhow::Context;
use core_types::AppConfig;
use directories::BaseDirs;
use tracing::{info, warn};

const APP_DIR_NAME: &str = "PoQoL";
const CONFIG_FILE_NAME: &str = "config.toml";
const LOG_FILE_NAME: &str = "poqol.log";

const CONFIG_HEADER: &str = "\
# Path of Quality of Life (PoQoL) configuration
# Location: %LOCALAPPDATA%\\PoQoL\\config.toml
# Edit values while PoQoL is closed or toggle overlay options from the Troubleshooting panel.

";

/// Outcome of loading `config.toml` on startup.
#[derive(Debug, Clone)]
pub struct LoadedConfig {
    pub config: AppConfig,
    pub path: PathBuf,
    pub created_default: bool,
    pub warning: Option<String>,
}

/// Returns `%LOCALAPPDATA%\PoQoL` (or falls back to `.` if OS directories cannot be queried).
#[must_use]
pub fn app_data_dir() -> PathBuf {
    BaseDirs::new()
        .map(|dirs| dirs.data_local_dir().join(APP_DIR_NAME))
        .unwrap_or_else(|| PathBuf::from("."))
}

/// Returns `%LOCALAPPDATA%\PoQoL\config.toml`.
#[must_use]
pub fn default_config_path() -> PathBuf {
    app_data_dir().join(CONFIG_FILE_NAME)
}

/// Returns `%LOCALAPPDATA%\PoQoL\poqol.log`.
#[must_use]
pub fn default_log_path() -> PathBuf {
    app_data_dir().join(LOG_FILE_NAME)
}

/// Loads `config.toml` from `%LOCALAPPDATA%\PoQoL\config.toml`, creating a default file if missing.
pub fn load_or_create() -> LoadedConfig {
    load_or_create_at(&default_config_path())
}

/// Loads `config.toml` from an explicit path, creating defaults if it does not yet exist.
pub fn load_or_create_at(path: &Path) -> LoadedConfig {
    if !path.exists() {
        let config = AppConfig::default();
        match save_at(path, &config) {
            Ok(()) => {
                info!(path = %path.display(), "Created default config.toml");
                return LoadedConfig {
                    config,
                    path: path.to_path_buf(),
                    created_default: true,
                    warning: None,
                };
            }
            Err(err) => {
                warn!(path = %path.display(), error = %err, "Failed to write default config.toml");
                return LoadedConfig {
                    config,
                    path: path.to_path_buf(),
                    created_default: false,
                    warning: Some(format!("Could not create config.toml: {err}")),
                };
            }
        }
    }

    match fs::read_to_string(path) {
        Ok(raw) => match toml::from_str::<AppConfig>(&raw) {
            Ok(config) => {
                info!(path = %path.display(), "Loaded config.toml");
                LoadedConfig {
                    config,
                    path: path.to_path_buf(),
                    created_default: false,
                    warning: None,
                }
            }
            Err(err) => {
                warn!(path = %path.display(), error = %err, "Failed to parse config.toml; using defaults");
                LoadedConfig {
                    config: AppConfig::default(),
                    path: path.to_path_buf(),
                    created_default: false,
                    warning: Some(format!(
                        "Invalid config.toml (using defaults without overwriting): {err}"
                    )),
                }
            }
        },
        Err(err) => {
            warn!(path = %path.display(), error = %err, "Failed to read config.toml; using defaults");
            LoadedConfig {
                config: AppConfig::default(),
                path: path.to_path_buf(),
                created_default: false,
                warning: Some(format!("Could not read config.toml: {err}")),
            }
        }
    }
}

/// Persists `AppConfig` as human-readable TOML.
pub fn save_at(path: &Path, config: &AppConfig) -> anyhow::Result<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)
            .with_context(|| format!("failed to create config directory {}", parent.display()))?;
    }

    let body = toml::to_string_pretty(config).context("failed to serialize AppConfig to TOML")?;
    let content = format!("{CONFIG_HEADER}{body}");
    fs::write(path, content)
        .with_context(|| format!("failed to write config file {}", path.display()))?;
    Ok(())
}

/// Opens the directory containing `config.toml` in Windows Explorer.
pub fn open_config_dir(config_path: &Path) -> anyhow::Result<()> {
    let dir = config_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));

    fs::create_dir_all(dir)
        .with_context(|| format!("failed to ensure config directory {}", dir.display()))?;

    #[cfg(windows)]
    {
        std::process::Command::new("explorer.exe")
            .arg(dir)
            .spawn()
            .with_context(|| format!("failed to open Explorer at {}", dir.display()))?;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_types::Locale;

    #[test]
    fn creates_loads_and_saves_config_toml() {
        let dir = std::env::temp_dir().join(format!("poqol-config-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("config.toml");

        let created = load_or_create_at(&path);
        assert!(created.created_default);
        assert!(created.warning.is_none());
        assert!(path.exists());

        let mut modified = created.config;
        modified.league = "Standard".to_owned();
        modified.locale = Locale::Ru;
        modified.overlay.follow_game_focus = false;
        modified.hotkeys.toggle_overlay = "Alt+Space".to_owned();

        save_at(&path, &modified).expect("save modified config");

        let reloaded = load_or_create_at(&path);
        assert!(!reloaded.created_default);
        assert!(reloaded.warning.is_none());
        assert_eq!(reloaded.config, modified);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn malformed_toml_falls_back_without_overwriting() {
        let dir = std::env::temp_dir().join(format!("poqol-bad-toml-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create temp dir");
        let path = dir.join("config.toml");
        fs::write(&path, "league = [broken toml").expect("write broken toml");

        let loaded = load_or_create_at(&path);
        assert!(loaded.warning.is_some());
        assert_eq!(loaded.config, AppConfig::default());
        assert_eq!(
            fs::read_to_string(&path).expect("read original file"),
            "league = [broken toml"
        );

        let _ = fs::remove_dir_all(&dir);
    }
}

use serde::{Deserialize, Serialize};
use std::fs;
use std::io::Write;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    pub microphone: Option<String>,
    pub model: String,
    pub language: String,
    pub autostart: bool,
    #[serde(default = "preview_enabled_by_default")]
    pub show_preview: bool,
    #[serde(default)]
    pub auto_paste: bool,
    #[serde(default)]
    pub setup_completed: bool,
    #[serde(default)]
    pub force_cpu: bool,
}

fn preview_enabled_by_default() -> bool {
    true
}

impl Default for Config {
    fn default() -> Self {
        Self {
            microphone: Some("pulse".into()),
            model: "small".into(),
            language: "de".into(),
            autostart: false,
            show_preview: preview_enabled_by_default(),
            auto_paste: false,
            setup_completed: false,
            force_cpu: false,
        }
    }
}

fn config_path() -> PathBuf {
    dirs_path().join("config.toml")
}

fn dirs_path() -> PathBuf {
    let base = std::env::var("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| {
            let home = std::env::var("HOME").unwrap_or_else(|_| "/tmp".into());
            PathBuf::from(home).join(".config")
        });
    base.join("vooox")
}

fn autostart_path() -> PathBuf {
    let base = std::env::var("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| {
            let home = std::env::var("HOME").unwrap_or_else(|_| "/tmp".into());
            PathBuf::from(home).join(".config")
        });
    base.join("autostart").join("vooox.desktop")
}

impl Config {
    pub fn load() -> Self {
        let path = config_path();
        if let Ok(text) = fs::read_to_string(&path) {
            toml::from_str(&text).unwrap_or_default()
        } else {
            Self::default()
        }
    }

    pub fn save(&self) -> std::io::Result<()> {
        let dir = dirs_path();
        fs::create_dir_all(&dir)?;
        let text = toml::to_string_pretty(self).expect("config serialization");
        fs::write(config_path(), text)?;
        self.sync_autostart()
    }

    fn sync_autostart(&self) -> std::io::Result<()> {
        let path = autostart_path();
        if self.autostart {
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent)?;
            }
            // Inside an AppImage, current_exe() points into the FUSE mount
            // (/tmp/.mount_…/usr/bin/vooox) which disappears on exit. The
            // AppImage runtime sets $APPIMAGE to the stable .AppImage path
            // for exactly this purpose.
            let exe = std::env::var("APPIMAGE").unwrap_or_else(|_| {
                std::env::current_exe()
                    .unwrap_or_else(|_| PathBuf::from("vooox"))
                    .display()
                    .to_string()
            });
            let entry = format!(
                "[Desktop Entry]\nType=Application\nName=vooox\nExec={exe}\nHidden=false\nNoDisplay=false\nX-GNOME-Autostart-enabled=true\n"
            );
            let mut f = fs::File::create(&path)?;
            f.write_all(entry.as_bytes())?;
        } else if path.exists() {
            fs::remove_file(&path)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ENV_LOCK;
    use std::env;

    fn with_temp_config<F: FnOnce()>(f: F) {
        let _lock = ENV_LOCK.lock().unwrap();
        let tmp = tempfile::tempdir().unwrap();
        env::set_var("XDG_CONFIG_HOME", tmp.path());
        env::set_var("HOME", tmp.path()); // also pin HOME so autostart_path is predictable
        f();
        env::remove_var("XDG_CONFIG_HOME");
        env::remove_var("HOME");
        // tmp drops here, cleaning up the directory
    }

    #[test]
    fn default_config_roundtrip() {
        with_temp_config(|| {
            let cfg = Config::default();
            cfg.save().unwrap();
            let loaded = Config::load();
            assert_eq!(loaded.model, cfg.model);
            assert_eq!(loaded.language, cfg.language);
        });
    }

    #[test]
    fn load_missing_returns_default() {
        with_temp_config(|| {
            let cfg = Config::load();
            assert_eq!(cfg.model, Config::default().model);
            assert!(cfg.show_preview);
        });
    }

    #[test]
    fn legacy_config_enables_preview_and_can_save_it_disabled() {
        with_temp_config(|| {
            fs::create_dir_all(dirs_path()).unwrap();
            fs::write(
                config_path(),
                r#"
model = "cohere-transcribe-2-q8_0"
language = "de"
autostart = false
panel_mode = "window"
auto_paste = true
"#,
            )
            .unwrap();

            let mut cfg = Config::load();
            assert!(cfg.show_preview);
            assert!(cfg.auto_paste);
            assert_eq!(cfg.model, "cohere-transcribe-2-q8_0");

            cfg.show_preview = false;
            cfg.save().unwrap();
            assert!(!Config::load().show_preview);
            assert!(!fs::read_to_string(config_path())
                .unwrap()
                .contains("panel_mode"));
        });
    }

    #[test]
    fn save_creates_autostart_file() {
        with_temp_config(|| {
            let mut cfg = Config::default();
            cfg.autostart = true;
            cfg.save().unwrap();
            assert!(autostart_path().exists());

            cfg.autostart = false;
            cfg.save().unwrap();
            assert!(!autostart_path().exists());
        });
    }
}

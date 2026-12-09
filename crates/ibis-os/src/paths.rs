//! Where the app keeps its settings, for every part that reads them: the
//! engine, the command line and the shells before the engine starts.
use std::path::PathBuf;

/// The app's settings folder under the config directory, one name per system.
/// Every channel of the app (Nightly and the numbered releases) shares it. The
/// pickers write it and the command line's `--app-libraries` reads it, so both
/// always name the same file.
pub const PROFILE: &str = if cfg!(target_os = "macos") {
    "com.ibiscite.ibis.native"
} else {
    "com.ibiscite.ibis.nightly"
};

/// The settings root for the current platform, with an explicit override.
pub fn config_dir() -> Option<PathBuf> {
    let var = |name: &str| {
        std::env::var_os(name)
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
    };
    if let Some(config) = var("IBIS_CONFIG_DIR").filter(|path| path.is_absolute()) {
        Some(config)
    } else if cfg!(target_os = "macos") {
        var("HOME").map(|home| home.join("Library/Application Support"))
    } else if cfg!(windows) {
        var("APPDATA")
    } else {
        var("XDG_CONFIG_HOME")
            .filter(|path| path.is_absolute())
            .or_else(|| var("HOME").map(|home| home.join(".config")))
    }
}

/// The app's settings file.
pub fn settings_file() -> Option<PathBuf> {
    config_dir().map(|config| config.join(PROFILE).join("settings.json"))
}

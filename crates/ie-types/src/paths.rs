//! Per-OS data, config and log directories (docs/16 §5).
//!
//! This is the only place in `ie-types` that touches the environment. It is for hosts and
//! the CLI: `ie-sim` must not call it (enforced by `crates/ie-sim/clippy.toml`).

use std::ffi::OsString;
use std::fmt;
use std::path::{Path, PathBuf};

use directories::ProjectDirs;

/// Environment variable that relocates every IE directory (portable installs).
pub const HOME_ENV: &str = "IE_HOME";

/// Where IE keeps its files.
#[derive(Clone, Eq, PartialEq, Debug)]
pub struct IePaths {
    /// Saves, user packs and reports. Local and non-synced (docs/16 §5).
    pub data: PathBuf,
    /// Configuration.
    pub config: PathBuf,
    /// Log files.
    pub logs: PathBuf,
}

/// The OS did not tell us where the user's home directory is.
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub struct NoHomeDirectory;

impl fmt::Display for NoHomeDirectory {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("cannot determine the home directory; set IE_HOME or pass --home")
    }
}

impl std::error::Error for NoHomeDirectory {}

/// Resolve the directories, reading `IE_HOME` from the environment.
///
/// Precedence: `cli_home` (`--home`), then `IE_HOME`, then the OS defaults. An empty
/// override counts as absent.
pub fn ie_paths(cli_home: Option<&Path>) -> Result<IePaths, NoHomeDirectory> {
    ie_paths_with_env(cli_home, std::env::var_os(HOME_ENV))
}

/// Like [`ie_paths`] with the `IE_HOME` value passed in, so it can be tested without
/// touching the process environment.
pub fn ie_paths_with_env(
    cli_home: Option<&Path>,
    env_home: Option<OsString>,
) -> Result<IePaths, NoHomeDirectory> {
    let cli = cli_home
        .filter(|p| !p.as_os_str().is_empty())
        .map(Path::to_path_buf);
    let env = env_home.filter(|v| !v.is_empty()).map(PathBuf::from);
    match cli.or(env) {
        Some(home) => Ok(portable(&home)),
        None => os_defaults(),
    }
}

/// Layout under an explicit home: `<home>/{data,config,logs}`.
fn portable(home: &Path) -> IePaths {
    IePaths {
        data: home.join("data"),
        config: home.join("config"),
        logs: home.join("logs"),
    }
}

/// The OS-specific table of docs/16 §5.
fn os_defaults() -> Result<IePaths, NoHomeDirectory> {
    let dirs = ProjectDirs::from("", "", "Ingladibus").ok_or(NoHomeDirectory)?;
    let logs = if cfg!(target_os = "windows") {
        // `%LOCALAPPDATA%\Ingladibus\data` -> sibling `%LOCALAPPDATA%\Ingladibus\logs`.
        dirs.data_local_dir().with_file_name("logs")
    } else if cfg!(target_os = "macos") {
        // `~/Library/Application Support/Ingladibus` -> `~/Library/Logs/Ingladibus`.
        let support = dirs.data_local_dir();
        let library = support
            .parent()
            .and_then(Path::parent)
            .ok_or(NoHomeDirectory)?;
        library.join("Logs").join("Ingladibus")
    } else {
        // `$XDG_STATE_HOME/ingladibus` (`~/.local/state/ingladibus`).
        dirs.state_dir()
            .map_or_else(|| dirs.data_local_dir().join("logs"), Path::to_path_buf)
    };
    Ok(IePaths {
        // Local, not roaming: SQLite WAL must not live on a synced share.
        data: dirs.data_local_dir().to_path_buf(),
        config: dirs.config_dir().to_path_buf(),
        logs,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ends_with(path: &Path, tail: &str) -> bool {
        path.ends_with(tail)
    }

    #[test]
    fn cli_home_wins_over_env() {
        let p = ie_paths_with_env(Some(Path::new("/x/cli")), Some("/x/env".into())).unwrap();
        assert_eq!(p.data, Path::new("/x/cli").join("data"));
        assert_eq!(p.config, Path::new("/x/cli").join("config"));
        assert_eq!(p.logs, Path::new("/x/cli").join("logs"));
    }

    #[test]
    fn env_home_used_without_cli() {
        let p = ie_paths_with_env(None, Some("/x/env".into())).unwrap();
        assert_eq!(p.data, Path::new("/x/env").join("data"));
    }

    #[test]
    fn empty_overrides_fall_back_to_os_defaults() {
        let defaults = os_defaults().unwrap();
        assert_eq!(
            ie_paths_with_env(Some(Path::new("")), Some(OsString::new())).unwrap(),
            defaults
        );
        assert_eq!(ie_paths_with_env(None, None).unwrap(), defaults);
    }

    #[test]
    fn os_defaults_are_distinct_absolute_paths() {
        let p = os_defaults().unwrap();
        for dir in [&p.data, &p.config, &p.logs] {
            assert!(dir.is_absolute(), "{dir:?}");
        }
        assert_ne!(p.data, p.logs);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_layout() {
        let p = os_defaults().unwrap();
        assert!(
            ends_with(&p.data, "Library/Application Support/Ingladibus"),
            "{:?}",
            p.data
        );
        assert!(
            ends_with(&p.config, "Library/Application Support/Ingladibus"),
            "{:?}",
            p.config
        );
        assert!(
            ends_with(&p.logs, "Library/Logs/Ingladibus"),
            "{:?}",
            p.logs
        );
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn windows_layout() {
        let p = os_defaults().unwrap();
        assert!(ends_with(&p.data, "Ingladibus\\data"), "{:?}", p.data);
        assert!(ends_with(&p.config, "Ingladibus\\config"), "{:?}", p.config);
        assert!(ends_with(&p.logs, "Ingladibus\\logs"), "{:?}", p.logs);
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    #[test]
    fn linux_layout() {
        let p = os_defaults().unwrap();
        assert!(ends_with(&p.data, "ingladibus"), "{:?}", p.data);
        assert!(ends_with(&p.config, "ingladibus"), "{:?}", p.config);
        assert!(ends_with(&p.logs, "ingladibus"), "{:?}", p.logs);
    }
}

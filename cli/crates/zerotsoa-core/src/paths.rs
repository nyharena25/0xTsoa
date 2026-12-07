use std::env;
use std::path::{Path, PathBuf};

/// XDG-compliant directories used by `zerotsoa`, maintaining compatibility with
/// `src/lib/installer-runtime.sh` (`OXTSOA_DIR`, `XDG_STATE_HOME`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZeroTsoaPaths {
    pub home: PathBuf,
    pub cache_dir: PathBuf,
    pub data_dir: PathBuf,
    pub state_dir: PathBuf,
    pub config_dir: PathBuf,
}

impl ZeroTsoaPaths {
    /// Resolve directories from the current process environment.
    pub fn from_env() -> Option<Self> {
        let home = PathBuf::from(env::var_os("HOME")?);
        Some(Self::from_home_and_env(
            home,
            env::var_os("OXTSOA_DIR").map(PathBuf::from),
            env::var_os("XDG_CACHE_HOME").map(PathBuf::from),
            env::var_os("XDG_DATA_HOME").map(PathBuf::from),
            env::var_os("XDG_STATE_HOME").map(PathBuf::from),
            env::var_os("XDG_CONFIG_HOME").map(PathBuf::from),
        ))
    }

    pub fn from_home_and_env(
        home: PathBuf,
        oxtsoa_dir: Option<PathBuf>,
        xdg_cache: Option<PathBuf>,
        xdg_data: Option<PathBuf>,
        xdg_state: Option<PathBuf>,
        xdg_config: Option<PathBuf>,
    ) -> Self {
        let cache_dir = oxtsoa_dir.unwrap_or_else(|| {
            xdg_cache
                .unwrap_or_else(|| home.join(".cache"))
                .join("0xtsoa")
        });
        let data_dir = xdg_data
            .unwrap_or_else(|| home.join(".local/share"))
            .join("0xtsoa");
        let state_dir = xdg_state
            .unwrap_or_else(|| home.join(".local/state"))
            .join("0xtsoa");
        let config_dir = xdg_config
            .unwrap_or_else(|| home.join(".config"))
            .join("0xtsoa");

        Self {
            home,
            cache_dir,
            data_dir,
            state_dir,
            config_dir,
        }
    }

    pub fn packages_dir(&self) -> PathBuf {
        self.data_dir.join("packages")
    }

    pub fn store_dir(&self) -> PathBuf {
        self.state_dir.join("store")
    }

    pub fn tx_dir(&self) -> PathBuf {
        self.state_dir.join("tx")
    }

    pub fn undone_dir(&self) -> PathBuf {
        self.state_dir.join("undone")
    }

    pub fn legacy_backups_dir(&self) -> PathBuf {
        self.state_dir.join("backups")
    }

    pub fn lock_file(&self) -> PathBuf {
        self.state_dir.join("lock.toml")
    }

    pub fn credentials_file(&self) -> PathBuf {
        self.config_dir.join("credentials.toml")
    }

    pub fn taps_file(&self) -> PathBuf {
        self.config_dir.join("taps.toml")
    }

    pub fn for_testing(home: &Path) -> Self {
        Self::from_home_and_env(home.to_path_buf(), None, None, None, None, None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oxtsoa_dir_overrides_xdg_cache() {
        let p = ZeroTsoaPaths::from_home_and_env(
            PathBuf::from("/home/alice"),
            Some(PathBuf::from("/tmp/custom-cache")),
            Some(PathBuf::from("/home/alice/.my-cache")),
            None,
            Some(PathBuf::from("/home/alice/.state")),
            None,
        );
        assert_eq!(p.cache_dir, PathBuf::from("/tmp/custom-cache"));
        assert_eq!(p.state_dir, PathBuf::from("/home/alice/.state/0xtsoa"));
        assert_eq!(p.lock_file(), PathBuf::from("/home/alice/.state/0xtsoa/lock.toml"));
    }
}

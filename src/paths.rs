use std::path::PathBuf;

use tracing::warn;

/// Test-only home directory override.
///
/// Tests that touch the filesystem must never read or write the real
/// `~/.foc-devnet`. An environment variable would work, but it is
/// process-global and leaks across the parallel test threads; this override is
/// guarded by a process-wide lock so only one test can point path resolution at
/// a temporary directory at a time.
#[cfg(test)]
mod test_support {
    use std::path::{Path, PathBuf};
    use std::sync::{Mutex, MutexGuard};

    static OVERRIDE: Mutex<Option<PathBuf>> = Mutex::new(None);
    static TEST_LOCK: Mutex<()> = Mutex::new(());

    fn test_lock() -> MutexGuard<'static, ()> {
        // A panicking test poisons the lock; later tests should still run.
        TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn override_slot() -> MutexGuard<'static, Option<PathBuf>> {
        OVERRIDE.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Holds the shared path-resolution lock for the duration of a test.
    ///
    /// Constructed with [`TestHome::new`], it redirects `foc_devnet_home()` to
    /// the supplied directory. Constructed with [`TestHome::lock_only`], it
    /// only serializes against other path tests, for cases that exercise
    /// `FOC_DEVNET_BASEDIR` handling directly.
    pub struct TestHome {
        _lock: MutexGuard<'static, ()>,
    }

    impl TestHome {
        pub fn new(dir: &Path) -> Self {
            let guard = test_lock();
            *override_slot() = Some(dir.to_path_buf());
            Self { _lock: guard }
        }

        pub fn lock_only() -> Self {
            let lock = test_lock();
            Self { _lock: lock }
        }
    }

    impl Drop for TestHome {
        fn drop(&mut self) {
            *override_slot() = None;
        }
    }

    pub(super) fn override_dir() -> Option<PathBuf> {
        override_slot().clone()
    }
}

#[cfg(test)]
pub(crate) use test_support::TestHome;

/// Returns the path to the foc-devnet home directory.
/// First checks for $FOC_DEVNET_BASEDIR environment variable.
/// If not set, defaults to ~/.foc-devnet
/// Supports tilde expansion for paths like ~/my-foc-devnet
pub fn foc_devnet_home() -> PathBuf {
    #[cfg(test)]
    {
        if let Some(test_home) = test_support::override_dir() {
            return test_home;
        }
    }

    let default_path = || {
        dirs::home_dir()
            .unwrap_or_else(|| PathBuf::from("/tmp"))
            .join(".foc-devnet")
    };

    if let Ok(base_dir) = std::env::var("FOC_DEVNET_BASEDIR") {
        if !base_dir.trim().is_empty() {
            PathBuf::from(shellexpand::tilde(&base_dir).as_ref())
        } else {
            warn!("env var $FOC_DEVNET_BASEDIR is set but empty, falling back to default path");
            default_path()
        }
    } else {
        default_path()
    }
}

/// Returns the path to the foc-devnet logs directory, e.g., ~/.foc-devnet/logs
pub fn foc_devnet_logs() -> PathBuf {
    foc_devnet_home().join("logs")
}

/// Returns the path to the foc-devnet tmp directory, e.g., ~/.foc-devnet/tmp
pub fn foc_devnet_tmp() -> PathBuf {
    foc_devnet_home().join("tmp")
}

/// Returns the path to the foc-devnet runs directory, e.g., ~/.foc-devnet/run
pub fn foc_devnet_runs() -> PathBuf {
    foc_devnet_home().join("run")
}

/// Returns the path to a specific run directory
/// e.g., ~/.foc-devnet/run/20231218_123456
pub fn foc_devnet_run_dir(run_id: &str) -> PathBuf {
    foc_devnet_runs().join(run_id)
}

/// Returns the path to the execution log for a specific run
pub fn foc_devnet_run_log_file(run_id: &str) -> PathBuf {
    foc_devnet_run_dir(run_id).join("setup.log")
}

/// Returns the path to the version file for a specific run
pub fn foc_devnet_run_version_file(run_id: &str) -> PathBuf {
    foc_devnet_run_dir(run_id).join("version.txt")
}

/// Returns the path to the contract addresses file for a specific run
pub fn contract_addresses_file(run_id: &str) -> PathBuf {
    foc_devnet_run_dir(run_id).join("contract_addresses.json")
}

/// Returns the path to the foc-devnet bin directory, e.g., ~/.foc-devnet/bin
pub fn foc_devnet_bin() -> PathBuf {
    foc_devnet_home().join("bin")
}

/// Returns the path to the foc-devnet state directory, e.g., ~/.foc-devnet/state
pub fn foc_devnet_state() -> PathBuf {
    foc_devnet_home().join("state")
}

/// Returns the path to the latest run symlink, e.g., ~/.foc-devnet/state/latest
pub fn foc_devnet_state_latest() -> PathBuf {
    foc_devnet_state().join("latest")
}

/// Returns the path to the foc-devnet keys directory, e.g., ~/.foc-devnet/keys
pub fn foc_devnet_keys() -> PathBuf {
    foc_devnet_home().join("keys")
}

/// Returns the path to the poison file, e.g., ~/.foc-devnet/state/.poison
pub fn poison_file() -> PathBuf {
    foc_devnet_state().join(".poison")
}

/// Returns the path to the FOC metadata file for a specific run
pub fn foc_metadata_file(run_id: &str) -> PathBuf {
    foc_devnet_run_dir(run_id).join("foc_metadata.json")
}

/// Returns the path to the step context file for a specific run
pub fn step_context_file(run_id: &str) -> PathBuf {
    foc_devnet_run_dir(run_id).join("step_context.json")
}

/// Returns the path to the devnet info file for a specific run
/// This is the versioned, stable schema JSON file for external consumers.
pub fn devnet_info_file(run_id: &str) -> PathBuf {
    foc_devnet_run_dir(run_id).join("devnet-info.json")
}

/// Returns the path to the PDP_SP_X provider ID file for a specific run
pub fn pdp_sp_provider_id_file(run_id: &str, sp_idx: usize) -> PathBuf {
    foc_devnet_run_dir(run_id)
        .join("pdp_sps")
        .join(format!("{}.provider_id.json", sp_idx))
}

/// Returns the path to the foc-devnet remote pulls directory, e.g., ~/.foc-devnet/remote-pulls
pub fn foc_devnet_code() -> PathBuf {
    foc_devnet_home().join("code")
}

/// Returns the path to the "lotus" repository
pub fn foc_devnet_lotus_repo() -> PathBuf {
    foc_devnet_code().join("lotus")
}

/// Returns the path to the "curio" repository
pub fn foc_devnet_curio_repo() -> PathBuf {
    foc_devnet_code().join("curio")
}

/// Returns the path to the "filecoin-services" repository
pub fn foc_devnet_filecoin_services_repo() -> PathBuf {
    foc_devnet_code().join("filecoin-services")
}

/// Returns the path to the "pdp" repository
pub fn foc_devnet_pdp_repo() -> PathBuf {
    foc_devnet_code().join("pdp")
}

/// Returns the path to the "multicall3" repository
pub fn foc_devnet_multicall3_repo() -> PathBuf {
    foc_devnet_code().join("multicall3")
}

/// Returns the path to the foc-devnet artifacts directory, e.g., ~/.foc-devnet/artifacts
pub fn foc_devnet_artifacts() -> PathBuf {
    foc_devnet_home().join("artifacts")
}

/// Returns the path where docker volumes are stored, e.g., ~/.foc-devnet/docker/volumes
pub fn foc_devnet_docker_volumes() -> PathBuf {
    foc_devnet_home().join("docker").join("volumes")
}

/// Returns the path to the cache volumes directory, e.g., ~/.foc-devnet/docker/volumes/cache
pub fn foc_devnet_docker_volumes_cache() -> PathBuf {
    foc_devnet_docker_volumes().join("cache")
}

/// Returns the path to the run-specific volumes directory, e.g., ~/.foc-devnet/docker/volumes/run-specific
pub fn foc_devnet_docker_volumes_run_specific_root() -> PathBuf {
    foc_devnet_docker_volumes().join("run-specific")
}

/// Returns the path to a specific run's volumes directory, e.g., ~/.foc-devnet/docker/volumes/run-specific/<run_id>
pub fn foc_devnet_docker_volumes_run_specific(run_id: &str) -> PathBuf {
    foc_devnet_docker_volumes_run_specific_root().join(run_id)
}

/// Returns the path to the foc-devnet configuration, e.g., ~/.foc-devnet/config.toml
pub fn foc_devnet_config() -> PathBuf {
    foc_devnet_home().join("config.toml")
}

/// Host path where Filecoin proof parameters are cached globally.
pub const HOST_FILECOIN_PROOF_PARAMS_PATH: &str = "/var/tmp/filecoin-proof-parameters";

/// Returns the path to the global Filecoin proof parameters directory
/// e.g., /var/tmp/filecoin-proof-parameters
pub fn foc_devnet_proof_parameters() -> PathBuf {
    PathBuf::from(HOST_FILECOIN_PROOF_PARAMS_PATH)
}

/// Returns the path to store BLS keys for lotus
/// e.g., ~/.foc-devnet/docker/volumes/run-specific/<run_id>/lotus-keys
pub fn foc_devnet_lotus_keys(run_id: &str) -> PathBuf {
    foc_devnet_docker_volumes_run_specific(run_id).join("lotus-keys")
}

/// Returns the path to the pre-sealed sectors for genesis
/// e.g., ~/.foc-devnet/docker/volumes/run-specific/<run_id>/genesis-sectors
pub fn foc_devnet_genesis_sectors(run_id: &str) -> PathBuf {
    foc_devnet_docker_volumes_run_specific(run_id).join("genesis-sectors")
}

/// Returns the path to the pre-sealed sectors for miner 1 (t01000)
/// e.g., ~/.foc-devnet/docker/volumes/run-specific/<run_id>/genesis-sectors/lotus-miner
pub fn foc_devnet_genesis_sectors_lotus_miner(run_id: &str) -> PathBuf {
    foc_devnet_genesis_sectors(run_id).join("lotus-miner")
}

/// Returns the path to the pre-sealed sectors for a PDP SP miner (base-1 indexed)
///
/// PDP SP 1 = t01001, PDP SP 2 = t01002, etc.
/// e.g., ~/.foc-devnet/docker/volumes/run-specific/<run_id>/genesis-sectors/pdp-sp-1
pub fn foc_devnet_genesis_sectors_pdp_sp(run_id: &str, sp_index: usize) -> PathBuf {
    foc_devnet_genesis_sectors(run_id).join(format!("pdp-sp-{}", sp_index))
}

/// **DEPRECATED:** No longer used. Curio miners are now PDP Service Providers.
///
/// This path function remains for backward compatibility during cleanup operations.
/// e.g., ~/.foc-devnet/docker/volumes/run-specific/<run_id>/genesis-sectors/curio-miner
#[allow(dead_code)]
pub fn foc_devnet_genesis_sectors_curio_miner(run_id: &str) -> PathBuf {
    foc_devnet_genesis_sectors(run_id).join("curio-miner")
}

/// Returns the path to the genesis template
/// e.g., ~/.foc-devnet/docker/volumes/run-specific/<run_id>/genesis
pub fn foc_devnet_genesis(run_id: &str) -> PathBuf {
    foc_devnet_docker_volumes_run_specific(run_id).join("genesis")
}

/// Returns the path to the curio volumes directory
/// e.g., ~/.foc-devnet/docker/volumes/run-specific/<run_id>/curio
pub fn foc_devnet_curio_volumes(run_id: &str) -> PathBuf {
    foc_devnet_docker_volumes_run_specific(run_id).join("curio")
}

/// Returns the path to a specific curio SP volume directory (base-1 indexed)
/// e.g., ~/.foc-devnet/docker/volumes/run-specific/<run_id>/curio/1
pub fn foc_devnet_curio_sp_volume(run_id: &str, sp_index: usize) -> PathBuf {
    foc_devnet_curio_volumes(run_id).join(sp_index.to_string())
}

/// Returns the path to the project root directory
/// This is determined by finding the directory containing Cargo.toml
pub fn project_root() -> Result<PathBuf, std::io::Error> {
    // Get the current executable path
    let exe_path = std::env::current_exe()?;

    // Walk up from the executable until we find Cargo.toml
    let mut current = exe_path.parent();
    while let Some(dir) = current {
        let cargo_toml = dir.join("Cargo.toml");
        if cargo_toml.exists() {
            return Ok(dir.to_path_buf());
        }
        current = dir.parent();
    }

    // Fallback: use CARGO_MANIFEST_DIR if available (during build/test)
    if let Ok(manifest_dir) = std::env::var("CARGO_MANIFEST_DIR") {
        return Ok(PathBuf::from(manifest_dir));
    }

    // Last resort: current directory
    std::env::current_dir()
}

// Constants for container paths
/// Container path where Filecoin proof parameters are mounted
pub const CONTAINER_FILECOIN_PROOF_PARAMS_PATH: &str = "/var/tmp/filecoin-proof-parameters";

#[cfg(test)]
mod tests {
    use super::*;
    use std::env;

    /// Sets and restores an environment variable while holding the shared
    /// path-resolution lock, so no concurrent test observes the change.
    struct EnvGuard {
        key: &'static str,
        original: Option<String>,
        _lock: TestHome,
    }

    impl EnvGuard {
        fn new(key: &'static str, value: Option<&str>) -> Self {
            let lock = TestHome::lock_only();
            let original = env::var(key).ok();
            match value {
                Some(v) => env::set_var(key, v),
                None => env::remove_var(key),
            }
            EnvGuard {
                key,
                original,
                _lock: lock,
            }
        }
    }

    impl Drop for EnvGuard {
        fn drop(&mut self) {
            match &self.original {
                Some(v) => env::set_var(self.key, v),
                None => env::remove_var(self.key),
            }
        }
    }

    #[test]
    fn test_foc_devnet_home_with_custom_basedir() {
        let _guard = EnvGuard::new("FOC_DEVNET_BASEDIR", Some("/tmp/my-foc-devnet"));
        let path = foc_devnet_home();
        assert_eq!(path, PathBuf::from("/tmp/my-foc-devnet"));
    }

    #[test]
    fn test_foc_devnet_home_with_tilde_expansion() {
        let _guard = EnvGuard::new("FOC_DEVNET_BASEDIR", Some("~/my-foc-devnet"));
        let path = foc_devnet_home();

        // Path should be expanded to actual home directory
        let home = dirs::home_dir().unwrap();
        assert!(path.starts_with(&home));
        assert!(path.ends_with("my-foc-devnet"));
    }

    #[test]
    fn test_foc_devnet_home_with_empty_basedir() {
        let _guard = EnvGuard::new("FOC_DEVNET_BASEDIR", Some(""));
        let path = foc_devnet_home();

        // Should fall back to default ~/.foc-devnet
        let expected = dirs::home_dir()
            .unwrap_or_else(|| PathBuf::from("/tmp"))
            .join(".foc-devnet");
        assert_eq!(path, expected);
    }

    #[test]
    fn test_foc_devnet_home_with_whitespace_basedir() {
        let _guard = EnvGuard::new("FOC_DEVNET_BASEDIR", Some("   "));
        let path = foc_devnet_home();

        // Should fall back to default ~/.foc-devnet when only whitespace
        let expected = dirs::home_dir()
            .unwrap_or_else(|| PathBuf::from("/tmp"))
            .join(".foc-devnet");
        assert_eq!(path, expected);
    }

    #[test]
    fn test_foc_devnet_home_no_env_var() {
        let _guard = EnvGuard::new("FOC_DEVNET_BASEDIR", None);

        let path = foc_devnet_home();

        // Should use default ~/.foc-devnet
        let expected = dirs::home_dir()
            .unwrap_or_else(|| PathBuf::from("/tmp"))
            .join(".foc-devnet");
        assert_eq!(path, expected);
    }

    #[test]
    fn test_dependent_paths_use_foc_devnet_home() {
        let _guard = EnvGuard::new("FOC_DEVNET_BASEDIR", Some("/tmp/test-foc"));

        // All dependent paths should use the custom base directory
        assert!(foc_devnet_logs().starts_with("/tmp/test-foc"));
        assert_eq!(foc_devnet_logs(), PathBuf::from("/tmp/test-foc/logs"));

        assert!(foc_devnet_tmp().starts_with("/tmp/test-foc"));
        assert_eq!(foc_devnet_tmp(), PathBuf::from("/tmp/test-foc/tmp"));

        assert!(foc_devnet_bin().starts_with("/tmp/test-foc"));
        assert_eq!(foc_devnet_bin(), PathBuf::from("/tmp/test-foc/bin"));
    }

    #[test]
    fn test_proof_parameters_use_global_cache_path() {
        assert_eq!(
            foc_devnet_proof_parameters(),
            PathBuf::from(HOST_FILECOIN_PROOF_PARAMS_PATH)
        );
    }

    #[test]
    fn test_proof_parameters_ignore_custom_basedir() {
        let _guard = EnvGuard::new("FOC_DEVNET_BASEDIR", Some("/tmp/test-foc"));

        assert_eq!(
            foc_devnet_proof_parameters(),
            PathBuf::from("/var/tmp/filecoin-proof-parameters")
        );
    }
}

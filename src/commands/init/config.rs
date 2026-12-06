//! Configuration generation utilities for foc-devnet initialization.
//!
//! This module handles the generation of default configuration files
//! and application of CLI overrides.

use std::fs;
use tracing::info;

use crate::config::{default_dependency_repository, Config, Location, LotusBuildType};
use crate::paths::foc_devnet_config;

/// Generate default configuration file if it doesn't exist.
///
/// If a config.toml already exists (e.g. preserved across `clean`), it is
/// reused as-is with any CLI overrides applied on top. Otherwise a
/// fresh default config is created.
///
/// Overrides can be provided for the Curio, Lotus, Filecoin Services, and PDP
/// locations, and for the Lotus build type.
///
/// # Arguments
/// * `curio_location` - Optional override for Curio repository location
/// * `lotus_location` - Optional override for Lotus repository location
/// * `lotus_build_type` - Optional override for the Lotus build type
/// * `filecoin_services_location` - Optional override for Filecoin Services repository location
/// * `pdp_location` - Optional override for PDP repository location
///
/// # Returns
/// Returns `Ok(())` on successful config generation, or an error if generation fails.
pub fn generate_default_config(
    curio_location: Option<String>,
    lotus_location: Option<String>,
    lotus_build_type: Option<LotusBuildType>,
    filecoin_services_location: Option<String>,
    pdp_location: Option<String>,
) -> Result<(), Box<dyn std::error::Error>> {
    let config_path = foc_devnet_config();

    if config_path.exists() {
        info!("Reusing existing config: {}", config_path.display());
        // Apply any CLI overrides to the existing config
        if curio_location.is_some()
            || lotus_location.is_some()
            || lotus_build_type.is_some()
            || filecoin_services_location.is_some()
            || pdp_location.is_some()
        {
            let content = fs::read_to_string(&config_path)?;
            let mut config: Config = toml::from_str(&content)
                .map_err(|e| format!("Failed to parse existing config: {}", e))?;
            apply_overrides(
                &mut config,
                curio_location,
                lotus_location,
                lotus_build_type,
                filecoin_services_location,
                pdp_location,
            )?;
            let updated = toml::to_string(&config)
                .map_err(|e| format!("Failed to serialize config: {}", e))?;
            fs::write(&config_path, updated)?;
            info!("Applied CLI overrides to existing config");
        }
        return Ok(());
    }

    info!("Generating default config: {:?}", config_path);

    // Start with default config
    let mut config = Config::default();

    // Apply CLI overrides
    apply_overrides(
        &mut config,
        curio_location,
        lotus_location,
        lotus_build_type,
        filecoin_services_location,
        pdp_location,
    )?;

    let default_config = toml::to_string(&config)
        .map_err(|e| format!("Failed to serialize default config: {}", e))?;

    fs::write(&config_path, default_config)?;
    info!("Created default config: {}", config_path.display());

    Ok(())
}

/// Apply CLI overrides to a config.
fn apply_overrides(
    config: &mut Config,
    curio_location: Option<String>,
    lotus_location: Option<String>,
    lotus_build_type: Option<LotusBuildType>,
    filecoin_services_location: Option<String>,
    pdp_location: Option<String>,
) -> Result<(), Box<dyn std::error::Error>> {
    apply_location_override(
        &mut config.lotus,
        lotus_location,
        &default_dependency_repository("lotus"),
    )?;
    if let Some(lotus_build_type) = lotus_build_type {
        config.lotus_build_type = lotus_build_type;
    }
    apply_location_override(
        &mut config.curio,
        curio_location,
        &default_dependency_repository("curio"),
    )?;
    apply_location_override(
        &mut config.filecoin_services,
        filecoin_services_location,
        &default_dependency_repository("filecoin-services"),
    )?;
    if let Some(pdp_location) = pdp_location {
        let mut pdp = config.pdp.clone().unwrap_or_else(|| Location::GitBranch {
            url: default_dependency_repository("pdp"),
            branch: "main".to_string(),
        });
        apply_location_override(
            &mut pdp,
            Some(pdp_location),
            &default_dependency_repository("pdp"),
        )?;
        config.pdp = Some(pdp);
    }

    Ok(())
}

/// Apply a location override to a Location field if the override string is provided.
///
/// This function parses the override string and updates the location accordingly.
/// If no override is provided, the location remains unchanged.
///
/// # Arguments
/// * `location` - The location field to potentially update
/// * `override_str` - The override string to parse (optional)
/// * `default_url` - Default URL to use if location is LocalSource
///
/// # Returns
/// Returns `Ok(())` if override is applied successfully, or an error if parsing fails.
pub fn apply_location_override(
    location: &mut Location,
    override_str: Option<String>,
    default_url: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    if let Some(loc_str) = override_str {
        let url = match *location {
            Location::GitTag { ref url, .. } => url.clone(),
            Location::GitCommit { ref url, .. } => url.clone(),
            Location::GitBranch { ref url, .. } => url.clone(),
            Location::LocalSource { .. } => default_url.to_string(),
        };
        *location = Location::resolve_with_default(&loc_str, &url)
            .map_err(|e| format!("Invalid location: {}", e))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths::TestHome;

    fn saved_lotus_build_type() -> LotusBuildType {
        let content = fs::read_to_string(foc_devnet_config()).unwrap();
        toml::from_str::<Config>(&content).unwrap().lotus_build_type
    }

    #[test]
    fn lotus_build_type_override_applies_to_new_and_existing_config() {
        let home = tempfile::TempDir::new().unwrap();
        let _home = TestHome::new(home.path());

        generate_default_config(None, None, Some(LotusBuildType::Debug), None, None).unwrap();
        assert_eq!(saved_lotus_build_type(), LotusBuildType::Debug);

        generate_default_config(None, None, Some(LotusBuildType::TwoK), None, None).unwrap();
        assert_eq!(saved_lotus_build_type(), LotusBuildType::TwoK);
    }

    #[test]
    fn override_uses_manifest_repository_for_local_source_defaults() {
        let mut location = Location::LocalSource {
            dir: "/tmp/lotus".to_string(),
        };

        apply_location_override(
            &mut location,
            Some("gitbranch:test-branch".to_string()),
            &default_dependency_repository("lotus"),
        )
        .unwrap();

        assert_eq!(
            location,
            Location::GitBranch {
                url: default_dependency_repository("lotus"),
                branch: "test-branch".to_string(),
            }
        );
    }
}

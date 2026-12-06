//! Proof parameters management for genesis preparation.
//!
//! This module handles downloading and caching Filecoin proof parameters
//! required for lotus operations.

use std::error::Error;
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, ErrorKind};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use std::thread;
use std::time::{Duration, Instant};

use indicatif::{ProgressBar, ProgressStyle};
use tracing::{info, warn};

use crate::docker::{prepare_bind_source, push_bind_mount, push_read_only_bind_mount};
use crate::paths::{
    foc_devnet_bin, foc_devnet_proof_parameters, CONTAINER_FILECOIN_PROOF_PARAMS_PATH,
};
use crate::utils::retry::{retry_with_fixed_delay, DEFAULT_MAX_RETRIES, DEFAULT_RETRY_DELAY_SECS};

/// S3 URL for pre-packaged Filecoin proof parameters (2KiB sectors)
const PROOF_PARAMS_S3_URL: &str =
    "https://fil-proof-params-2k-cache.s3.us-east-2.amazonaws.com/filecoin-proof-params-2k.tar";
const LOTUS_FETCH_LOCK: &str = "fetch.lock";

/// Ensure Filecoin proof parameters are downloaded.
///
/// Parameters are downloaded once and cached in /var/tmp/filecoin-proof-parameters/
/// This directory is mounted into lotus containers at /var/tmp/filecoin-proof-parameters/
pub fn ensure_proof_parameters() -> Result<(), Box<dyn Error>> {
    let params_dir = foc_devnet_proof_parameters();

    if dir_has_entries(&params_dir)? && verify_proof_parameters(&params_dir)? {
        info!(
            "✓ Proof parameters already exist at: {}",
            params_dir.display()
        );
        return Ok(());
    }

    info!(
        "Proof parameter cache is missing, incomplete, or invalid at: {}",
        params_dir.display()
    );

    prepare_bind_source(&params_dir)?;
    info!("⬇ Downloading proof parameters (this may take a while)...");

    // Try primary method: lotus fetch-params
    let primary_result = download_via_lotus_fetch_params(&params_dir).and_then(|staging| {
        install_proof_parameters(staging.path(), &params_dir, verify_proof_parameters)
    });

    match primary_result {
        Ok(_) => {
            info!("✓ Proof parameters downloaded successfully via lotus fetch-params");
            return Ok(());
        }
        Err(e) => {
            warn!("Primary download method (lotus fetch-params) failed: {}", e);
            warn!("Falling back to S3 tarball download...");
        }
    }

    // Fallback: Download from S3
    download_from_s3(&params_dir)?;

    info!("✓ Proof parameters downloaded successfully via S3 fallback");
    Ok(())
}

/// Let Lotus validate its required files without allowing downloads or cache writes.
fn verify_proof_parameters(params_dir: &Path) -> Result<bool, Box<dyn Error>> {
    Ok(lotus_fetch_params_command(params_dir, true)?
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()?
        .success())
}

fn lotus_fetch_params_command(params_dir: &Path, offline: bool) -> Result<Command, Box<dyn Error>> {
    let mut args = vec![
        "run".to_string(),
        "--rm".to_string(),
        "-e".to_string(),
        "TRUST_PARAMS=0".to_string(),
        "-e".to_string(),
        format!(
            "FIL_PROOFS_PARAMETER_CACHE={}",
            CONTAINER_FILECOIN_PROOF_PARAMS_PATH
        ),
    ];
    push_read_only_bind_mount(&mut args, &foc_devnet_bin(), "/output")?;
    if offline {
        args.push("--network=none".to_string());
        push_read_only_bind_mount(&mut args, params_dir, CONTAINER_FILECOIN_PROOF_PARAMS_PATH)?;
    } else {
        push_bind_mount(&mut args, params_dir, CONTAINER_FILECOIN_PROOF_PARAMS_PATH)?;
    }
    args.extend([
        crate::constants::BUILDER_DOCKER_IMAGE.to_string(),
        "/output/lotus".to_string(),
        "fetch-params".to_string(),
        super::constants::PROOF_PARAMS_SECTOR_SIZE.to_string(),
    ]);
    let mut command = Command::new("docker");
    command.args(args);
    Ok(command)
}

/// Download proof parameters using lotus fetch-params.
///
/// This is the primary download method that uses the lotus binary's
/// built-in parameter fetching functionality.
fn download_via_lotus_fetch_params(params_dir: &Path) -> Result<tempfile::TempDir, Box<dyn Error>> {
    // Retry the download operation in case of network issues
    retry_with_fixed_delay(
        || {
            let staging_dir = proof_params_staging_dir("foc-proof-params-fetch-", params_dir)?;
            let staging_path = staging_dir.path().to_path_buf();
            let mut command = lotus_fetch_params_command(&staging_path, false)?;

            // Create a progress bar
            let pb = ProgressBar::new_spinner();
            pb.set_style(
                ProgressStyle::default_spinner()
                    .template("{spinner:.cyan} {msg}")
                    .unwrap()
                    .tick_chars("⠁⠂⠄⡀⢀⠠⠐⠈ "),
            );

            let start_time = Instant::now();
            let staging_path_for_progress = staging_path.clone();
            let stop_progress = Arc::new(AtomicBool::new(false));
            let stop_progress_clone = Arc::clone(&stop_progress);

            // Spawn a thread to update progress by monitoring directory size
            let pb_clone = pb.clone();
            let update_handle = thread::spawn(move || {
                while !stop_progress_clone.load(Ordering::Relaxed) {
                    thread::sleep(Duration::from_millis(500));

                    // Calculate directory size
                    if let Ok(size) = get_dir_size(&staging_path_for_progress) {
                        let elapsed = start_time.elapsed().as_secs_f64();
                        if elapsed > 0.0 {
                            let speed_mbps = (size as f64 / 1_048_576.0) / elapsed;
                            let total_mb = size as f64 / 1_048_576.0;
                            pb_clone.set_message(format!(
                                "Downloaded {:.1} MB ({:.2} MB/s)",
                                total_mb, speed_mbps
                            ));
                        }
                    }

                    pb_clone.tick();
                }
            });

            let output = command.stdout(Stdio::null()).output();

            stop_progress.store(true, Ordering::Relaxed);
            pb.finish_and_clear();
            let _ = update_handle.join();

            let output = output?;
            if !output.status.success() {
                return Err(format!(
                    "Failed to download proof parameters: {}",
                    String::from_utf8_lossy(&output.stderr)
                )
                .into());
            }

            if !dir_has_entries(&staging_path)? {
                return Err("lotus fetch-params produced no files".into());
            }

            Ok(staging_dir)
        },
        DEFAULT_MAX_RETRIES,
        DEFAULT_RETRY_DELAY_SECS,
        "Proof parameters download",
    )
}

/// Download proof parameters from S3 as a fallback.
///
/// This method downloads a pre-packaged tarball of proof parameters from S3,
/// extracts it, and places the files in the correct location.
fn download_from_s3(params_dir: &Path) -> Result<(), Box<dyn Error>> {
    let staging_dir = proof_params_staging_dir("foc-proof-params-s3-", params_dir)?;
    let tarball_path = staging_dir.path().join("filecoin-proof-params-2k.tar");
    let extract_dir = staging_dir.path().join("extracted");
    fs::create_dir_all(&extract_dir)?;

    // Download tarball with retry
    retry_with_fixed_delay(
        || {
            info!("Downloading proof parameters tarball from S3...");

            let pb = ProgressBar::new_spinner();
            pb.set_style(
                ProgressStyle::default_spinner()
                    .template("{spinner:.cyan} {msg}")
                    .unwrap()
                    .tick_chars("⠁⠂⠄⡀⢀⠠⠐⠈ "),
            );
            pb.set_message("Downloading tarball from S3...");

            let output = Command::new("curl")
                .args([
                    "-fL",
                    PROOF_PARAMS_S3_URL,
                    "-o",
                    &tarball_path.to_string_lossy(),
                ])
                .output()?;

            pb.finish_and_clear();

            if !output.status.success() {
                // Clean up failed download
                if tarball_path.exists() {
                    let _ = fs::remove_file(&tarball_path);
                }
                return Err(format!(
                    "Failed to download tarball from S3: {}",
                    String::from_utf8_lossy(&output.stderr)
                )
                .into());
            }

            Ok(())
        },
        DEFAULT_MAX_RETRIES,
        DEFAULT_RETRY_DELAY_SECS,
        "S3 tarball download",
    )?;

    // Extract tarball
    info!("Extracting proof parameters tarball...");
    let extract_output = Command::new("tar")
        .args([
            "-xf",
            &tarball_path.to_string_lossy(),
            "-C",
            &extract_dir.to_string_lossy(),
        ])
        .output()?;

    if !extract_output.status.success() {
        let _ = fs::remove_file(&tarball_path);
        return Err(format!(
            "Failed to extract tarball: {}",
            String::from_utf8_lossy(&extract_output.stderr)
        )
        .into());
    }

    // Clean up tarball after successful extraction
    if tarball_path.exists() {
        fs::remove_file(&tarball_path)?;
    }

    install_proof_parameters(&extract_dir, params_dir, verify_proof_parameters)
}

/// Calculate total size of a directory recursively
fn get_dir_size(path: &std::path::Path) -> std::io::Result<u64> {
    let mut total_size = 0u64;

    if path.is_dir() {
        for entry in fs::read_dir(path)? {
            let entry = entry?;
            let metadata = entry.metadata()?;

            if metadata.is_dir() {
                total_size += get_dir_size(&entry.path())?;
            } else {
                total_size += metadata.len();
            }
        }
    }

    Ok(total_size)
}

fn dir_has_entries(path: &Path) -> std::io::Result<bool> {
    Ok(path.is_dir() && path.read_dir()?.next().is_some())
}

fn proof_params_staging_dir(
    prefix: &str,
    params_dir: &Path,
) -> Result<tempfile::TempDir, Box<dyn Error>> {
    let staging_parent = params_dir.parent().unwrap_or_else(|| Path::new("/var/tmp"));
    fs::create_dir_all(staging_parent)?;

    Ok(tempfile::Builder::new()
        .prefix(prefix)
        .tempdir_in(staging_parent)?)
}

fn install_proof_parameters(
    staging: &Path,
    cache: &Path,
    verify: impl Fn(&Path) -> Result<bool, Box<dyn Error>>,
) -> Result<(), Box<dyn Error>> {
    if !verify(staging)? {
        return Err(format!(
            "Downloaded proof parameters failed Lotus verification in {}",
            staging.display()
        )
        .into());
    }

    fs::create_dir_all(cache).map_err(|error| {
        format!(
            "Failed to create proof parameter cache {}: {error}",
            cache.display()
        )
    })?;

    for entry in fs::read_dir(staging)? {
        let entry = entry?;
        let name = entry.file_name();
        // Lotus uses this lock for downloads. The shared cache has its own lock.
        if name == LOTUS_FETCH_LOCK || !entry.file_type()?.is_file() {
            continue;
        }

        let cached_file = cache.join(name);
        install_proof_parameter(&entry.path(), &cached_file).map_err(|error| {
            format!(
                "Failed to update cached proof parameter {}: {error}",
                cached_file.display()
            )
        })?;
    }

    if !verify(cache)? {
        return Err(format!(
            "Proof parameter cache failed Lotus verification after download in {}",
            cache.display()
        )
        .into());
    }

    Ok(())
}

fn install_proof_parameter(staged: &Path, cached: &Path) -> io::Result<()> {
    let cached_metadata = match fs::metadata(cached) {
        Ok(metadata) => Some(metadata),
        Err(error) if error.kind() == ErrorKind::NotFound => None,
        Err(error) => return Err(error),
    };
    if let Some(metadata) = cached_metadata {
        if metadata.is_file()
            && metadata.len() == fs::metadata(staged)?.len()
            && same_file_contents(staged, cached)?
        {
            return Ok(());
        }
    }

    match fs::rename(staged, cached) {
        Err(error) if error.kind() == ErrorKind::CrossesDevices => {
            // Stage a complete copy on the destination filesystem before replacing the file.
            let replacement = tempfile::NamedTempFile::new_in(cached.parent().unwrap())?;
            fs::copy(staged, replacement.path())?;
            replacement.persist(cached).map_err(|error| error.error)?;
            Ok(())
        }
        result => result,
    }
}

fn same_file_contents(first: &Path, second: &Path) -> io::Result<bool> {
    // Some parameters are gigabytes in size.
    let mut first = BufReader::new(File::open(first)?);
    let mut second = BufReader::new(File::open(second)?);
    loop {
        let first_bytes = first.fill_buf()?;
        let second_bytes = second.fill_buf()?;
        let count = first_bytes.len().min(second_bytes.len());
        if count == 0 {
            return Ok(first_bytes.is_empty() && second_bytes.is_empty());
        }
        if first_bytes[..count] != second_bytes[..count] {
            return Ok(false);
        }
        first.consume(count);
        second.consume(count);
    }
}

#[cfg(test)]
mod tests {
    use super::{dir_has_entries, install_proof_parameters, proof_params_staging_dir};
    use std::cell::RefCell;
    use std::fs;

    #[test]
    fn dir_has_entries_is_false_for_missing_directory() {
        let root = tempfile::tempdir().unwrap();
        assert!(!dir_has_entries(&root.path().join("missing")).unwrap());
    }

    #[test]
    fn install_repairs_corrupted_files_and_preserves_valid_files() {
        let root = tempfile::tempdir().unwrap();
        let staging = root.path().join("staging");
        let cache = root.path().join("cache");
        fs::create_dir_all(&staging).unwrap();
        fs::create_dir_all(&cache).unwrap();
        let files = [
            "valid.vk",
            "truncated.params",
            "corrupt.params",
            "missing.srs",
        ];
        for file in files {
            fs::write(staging.join(file), "good").unwrap();
        }
        fs::write(staging.join("fetch.lock"), "staging lock").unwrap();
        fs::write(cache.join("fetch.lock"), "cache lock").unwrap();
        fs::write(cache.join("valid.vk"), "good").unwrap();
        fs::write(cache.join("truncated.params"), "go").unwrap();
        fs::write(cache.join("corrupt.params"), "bad!").unwrap();
        fs::write(cache.join("other-sector.params"), "unrelated").unwrap();

        let verified = RefCell::new(Vec::new());
        install_proof_parameters(&staging, &cache, |path| {
            verified.borrow_mut().push(path.to_path_buf());
            for file in files {
                assert_eq!(fs::read(path.join(file))?, b"good");
            }
            Ok(true)
        })
        .unwrap();

        assert_eq!(verified.into_inner(), [staging.clone(), cache.clone()]);
        assert!(staging.join("valid.vk").is_file());
        assert_eq!(fs::read(cache.join("fetch.lock")).unwrap(), b"cache lock");
        assert_eq!(
            fs::read(cache.join("other-sector.params")).unwrap(),
            b"unrelated"
        );
    }

    #[test]
    fn install_leaves_cache_untouched_if_staging_verification_fails() {
        let root = tempfile::tempdir().unwrap();
        let staging = root.path().join("staging");
        let cache = root.path().join("cache");
        fs::create_dir_all(&staging).unwrap();
        fs::create_dir_all(&cache).unwrap();
        fs::write(staging.join("proof.params"), "bad!").unwrap();
        fs::write(cache.join("proof.params"), "good").unwrap();

        let error = install_proof_parameters(&staging, &cache, |path| {
            assert_eq!(path, staging);
            Ok(false)
        })
        .unwrap_err();

        assert!(error
            .to_string()
            .contains("Downloaded proof parameters failed"));
        assert_eq!(fs::read(cache.join("proof.params")).unwrap(), b"good");
    }

    #[test]
    fn install_reports_failure_if_final_cache_verification_fails() {
        let root = tempfile::tempdir().unwrap();
        let staging = root.path().join("staging");
        let cache = root.path().join("cache");
        fs::create_dir_all(&staging).unwrap();
        fs::write(staging.join("proof.params"), "good").unwrap();

        let error =
            install_proof_parameters(&staging, &cache, |path| Ok(path == staging)).unwrap_err();

        assert!(error
            .to_string()
            .contains("cache failed Lotus verification after download"));
        assert_eq!(fs::read(cache.join("proof.params")).unwrap(), b"good");
    }

    #[test]
    fn proof_params_staging_dir_uses_params_parent() {
        let root = tempfile::tempdir().unwrap();
        let params_dir = root.path().join("filecoin-proof-parameters");

        let staging_dir = proof_params_staging_dir("test-proof-params-", &params_dir).unwrap();

        assert_eq!(staging_dir.path().parent().unwrap(), root.path());
    }
}

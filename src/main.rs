//! Main entry point for foc-devnet.
//!
//! This module provides the main application entry point with command routing.

use clap::Parser;
use foc_devnet::cli::{Cli, Commands};
use foc_devnet::commands::init::InitOptions;
use foc_devnet::logger::init_logging;
use foc_devnet::poison;
use foc_devnet::run_id::generate_run_id;

mod main_app;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let cli = Cli::parse();

    // Generate a run ID for this execution and initialize logging
    let run_id = generate_run_id()?;
    init_logging(&run_id)?;

    // Logs can be inspected while another command is still running.
    let manages_poison = !matches!(&cli.command, Commands::Logs { .. });
    if manages_poison {
        poison::check_and_recover_poison()?;
    }

    let result = match cli.command {
        Commands::Start { parallel } => main_app::command_handlers::handle_start(parallel, run_id),
        Commands::Stop => main_app::command_handlers::handle_stop(),
        Commands::Clean { all, images } => main_app::command_handlers::handle_clean(all, images),
        Commands::Init {
            curio,
            lotus,
            lotus_build_type,
            filecoin_services,
            pdp,
            proof_params_dir,
            rand,
            no_docker_build,
        } => main_app::command_handlers::handle_init(InitOptions {
            curio_location: curio,
            lotus_location: lotus,
            lotus_build_type,
            filecoin_services_location: filecoin_services,
            pdp_location: pdp,
            proof_params_dir,
            use_random_mnemonic: rand,
            no_docker_build,
        }),
        Commands::Build { build_command } => {
            main_app::command_handlers::handle_build(build_command)
        }
        Commands::Status => main_app::command_handlers::handle_status(),
        Commands::Logs { follow, tail } => main_app::command_handlers::handle_logs(follow, tail),
        Commands::Version { notty } => main_app::version::handle_version(notty),
    };

    if manages_poison && result.is_ok() {
        poison::remove_poison()?;
    }
    result
}

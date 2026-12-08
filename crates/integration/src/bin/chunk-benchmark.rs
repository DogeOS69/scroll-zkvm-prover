#![feature(exit_status_error)]
//! Run `make bench-execute-chunk` to collect guest metrics.
use clap::Parser;
use openvm_benchmarks_utils::build_elf;
#[cfg(feature = "perf-metrics")]
use openvm_circuit::openvm_stark_sdk::bench::run_with_metric_collection;
use openvm_sdk::{DefaultStarkEngine, prover::verify_app_proof};
use scroll_zkvm_integration::testers::chunk::{
    ChunkProverTester, get_witness_from_env_or_builder, preset_chunk,
};
use scroll_zkvm_integration::{DIR_TESTRUN, ProverTester, WORKSPACE_ROOT};
use scroll_zkvm_prover::{build_guest_sdk, setup::read_app_config};
use std::{env, fs, process::Command};

#[derive(Parser)]
struct Args {
    /// Collect per-function metrics and generate flamegraphs.
    #[arg(long)]
    profiling: bool,
    /// Limit the memory budget for each proof segment in bytes.
    #[arg(long)]
    segment_max_memory: Option<usize>,
}

fn main() -> eyre::Result<()> {
    let args = Args::parse();
    eyre::ensure!(
        !args.profiling || cfg!(feature = "perf-metrics"),
        "--profiling requires the perf-metrics feature"
    );

    ChunkProverTester::setup(false)?;
    let output = DIR_TESTRUN.get().unwrap();
    fs::create_dir_all(output)?;
    let output = output.canonicalize()?;
    let metrics_path = output.join("metrics.json");
    let symbol_path = output.join("guest.syms");
    env::set_var("OUTPUT_PATH", &metrics_path);
    env::set_var("GUEST_SYMBOLS_PATH", &symbol_path);

    let project = WORKSPACE_ROOT.join(ChunkProverTester::PATH_PROJECT_ROOT);
    let app_config_path = project.join("openvm.toml");
    let mut app_config = read_app_config(&app_config_path)?;
    if let Some(max_memory) = args.segment_max_memory {
        app_config
            .app_vm_config
            .system
            .config
            .segmentation_max_memory = max_memory;
    }
    let sdk = build_guest_sdk(app_config, None)?;
    let profile = if args.profiling {
        "profiling"
    } else {
        "maxperf"
    };
    let elf = build_elf(&project, profile)?;
    let witness = get_witness_from_env_or_builder(&mut preset_chunk())?;
    let stdin = ChunkProverTester::build_guest_input(&witness)?;

    let run = || -> eyre::Result<()> {
        let mut prover = sdk.app_prover(elf)?.with_program_name("chunk-circuit");
        let proof = prover.prove(stdin)?;
        let _ = verify_app_proof::<DefaultStarkEngine>(&sdk.app_vk(), &proof)?;
        Ok(())
    };
    #[cfg(feature = "perf-metrics")]
    run_with_metric_collection("OUTPUT_PATH", run)?;
    #[cfg(not(feature = "perf-metrics"))]
    run()?;

    if args.profiling {
        Command::new("python3")
            .arg(WORKSPACE_ROOT.join("scripts/flamegraph.py"))
            .arg(metrics_path)
            .arg("--guest-symbols")
            .arg(symbol_path)
            .current_dir(output)
            .status()?
            .exit_ok()?;
    }
    Ok(())
}

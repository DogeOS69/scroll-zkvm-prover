use std::{
    path::PathBuf,
    sync::{Arc, OnceLock},
};

use openvm_circuit::arch::instructions::exe::VmExe;
use openvm_sdk::{
    DefaultStarkEngine, DeferralInput, F, Sdk, StdIn,
    config::{AggregationSystemParams, AggregationTreeConfig, AppConfig},
    keygen::{AggProvingKey, AppProvingKey},
    prover::StarkProver,
};
use openvm_sdk_config::SdkVmConfig;
#[cfg(not(feature = "cuda"))]
use openvm_sdk_config::SdkVmCpuBuilder as VmBuilder;
#[cfg(feature = "cuda")]
use openvm_sdk_config::SdkVmGpuBuilder as VmBuilder;
use scroll_zkvm_types::{
    proof::{ProofEnum, StarkProof, StarkProofStat},
    types_agg::ProgramCommitment,
    utils::serialize_vk,
    zkvm::{VmStarkVerifyingKey, program_commitment},
};
use scroll_zkvm_verifier::verifier::UniversalVerifier;
use tracing::instrument;

use crate::{
    Error,
    setup::{read_app_config, read_app_exe},
    task::ProvingTask,
};

mod deferral;
use deferral::StarkDeferral;
pub use deferral::configure_stark_deferral;

const AGG_TREE: AggregationTreeConfig = AggregationTreeConfig {
    num_children_leaf: 4,
    num_children_internal: 2,
};

type AppStarkProver = StarkProver<DefaultStarkEngine, VmBuilder>;

pub struct Prover {
    pub prover_name: String,
    pub app_exe: Arc<VmExe<F>>,
    pub config: ProverConfig,
    app_config: AppConfig<SdkVmConfig>,
    sdk: OnceLock<Sdk>,
    stark_prover: OnceLock<AppStarkProver>,
    external_agg_key: Option<(AggProvingKey, VmStarkVerifyingKey)>,
    deferral: Option<StarkDeferral>,
}

#[derive(Debug, Clone, Default)]
pub struct ProverConfig {
    pub path_app_exe: PathBuf,
    pub path_app_config: PathBuf,
    /// Optional runtime segmentation budget in bytes. The trace height bound
    /// comes from the application WHIR parameters in the guest configuration.
    pub segment_max_memory: Option<usize>,
}

impl Prover {
    #[instrument("Prover::setup")]
    pub fn setup(config: ProverConfig, name: Option<&str>) -> Result<Self, Error> {
        Self::setup_inner(config, name, None)
    }

    /// Supply an OpenVM 2 aggregation key and the independently trusted
    /// verification key for this executable and VM. Verify the aggregation key
    /// before initializing OpenVM and check the full baseline before first use.
    #[instrument("Prover::setup_with_agg_pk", skip_all)]
    pub fn setup_with_agg_pk(
        config: ProverConfig,
        name: Option<&str>,
        agg_pk: AggProvingKey,
        expected_vk: &VmStarkVerifyingKey,
    ) -> Result<Self, Error> {
        validate_external_agg_pk(&agg_pk, expected_vk)?;
        Self::setup_inner(config, name, Some((agg_pk, expected_vk.clone())))
    }

    fn setup_inner(
        config: ProverConfig,
        name: Option<&str>,
        external_agg_key: Option<(AggProvingKey, VmStarkVerifyingKey)>,
    ) -> Result<Self, Error> {
        let mut app_config = read_app_config(&config.path_app_config)?;
        if let Some(max_memory) = config.segment_max_memory {
            app_config
                .app_vm_config
                .system
                .config
                .segmentation_max_memory = max_memory;
        }
        let app_exe = Arc::new(read_app_exe(&config.path_app_exe)?);
        Ok(Self {
            prover_name: name.unwrap_or("universal").to_owned(),
            config,
            app_config,
            app_exe,
            sdk: OnceLock::new(),
            stark_prover: OnceLock::new(),
            external_agg_key,
            deferral: None,
        })
    }

    /// Enable batch proving using the trusted chunk verification asset.
    /// This checks that the generated deferral circuit matches the released VM config.
    pub fn enable_deferral(&mut self, child_vk: VmStarkVerifyingKey) -> Result<(), Error> {
        if self.app_config.app_vm_config.deferral.is_none() {
            return Err(Error::Keygen(
                "guest configuration has no STARK deferral extension".into(),
            ));
        }
        let deferral = StarkDeferral::new(&mut self.app_config, child_vk)?;
        self.deferral = Some(deferral);
        self.reset();
        Ok(())
    }

    /// Release cached application proving resources. The deferral setup and
    /// caller-supplied aggregation key are retained for the next proof.
    pub fn reset(&mut self) {
        self.stark_prover = OnceLock::new();
        self.sdk = OnceLock::new();
    }

    fn get_sdk(&self) -> Result<&Sdk, Error> {
        self.sdk.get_or_try_init(|| {
            if self.app_config.app_vm_config.deferral.is_some() && self.deferral.is_none() {
                return Err(Error::Keygen(
                    "enable STARK deferral with the trusted child key first".into(),
                ));
            }
            let mut builder = Sdk::builder().agg_tree_config(AGG_TREE);
            if let Some(deferral) = &self.deferral {
                builder = builder.deferral_agg_prover(deferral.agg_prover());
            }
            if let Some((agg_pk, expected_vk)) = &self.external_agg_key {
                let app_pk = AppProvingKey::keygen(self.app_config.clone())
                    .map_err(|e| Error::Keygen(e.to_string()))?;
                if app_pk.app_vm_pk.vm_pk.get_vk().pre_hash
                    != expected_vk.baseline.app_vk_commit.vk_pre_hash
                {
                    return Err(Error::Keygen(
                        "app configuration does not match the external aggregation key".into(),
                    ));
                }
                if self.deferral.as_ref().map(StarkDeferral::hook_commit)
                    != expected_vk.baseline.expected_def_hook_commit
                {
                    return Err(Error::Keygen(
                        "deferral hook does not match the external aggregation key".into(),
                    ));
                }
                builder = builder.app_pk(app_pk).agg_pk(agg_pk.clone());
            } else {
                builder = builder
                    .app_config(self.app_config.clone())
                    .agg_params(AggregationSystemParams::default());
            }
            let sdk = builder.build().map_err(|e| Error::Keygen(e.to_string()))?;
            if let Some((_, expected_vk)) = &self.external_agg_key {
                let prover = sdk
                    .prover(self.app_exe.clone())
                    .map_err(|e| Error::Keygen(e.to_string()))?;
                ensure_key_matches(
                    &prover.generate_baseline(),
                    &expected_vk.baseline,
                    "application baseline does not match the external aggregation key",
                )?;
                let _ = self.stark_prover.set(prover);
            }
            Ok(sdk)
        })
    }

    fn stark_prover(&self) -> Result<&AppStarkProver, Error> {
        // External key setup validates and may seed the prover along with the SDK.
        let sdk = self.get_sdk()?;
        self.stark_prover.get_or_try_init(|| {
            sdk.prover(self.app_exe.clone())
                .map_err(|e| Error::Keygen(e.to_string()))
        })
    }

    /// The verification material derived from this prover's trusted configuration.
    pub fn trusted_stark_vk(&self) -> Result<VmStarkVerifyingKey, Error> {
        let prover = self.stark_prover()?;
        Ok(VmStarkVerifyingKey {
            mvk: self.get_sdk()?.agg_vk().as_ref().clone(),
            baseline: prover.generate_baseline(),
        })
    }

    pub fn get_app_commitment(&self) -> ProgramCommitment {
        let prover = self.stark_prover().expect("failed to initialize prover");
        program_commitment(&prover.generate_baseline())
    }

    pub fn get_app_vk(&self) -> Vec<u8> {
        serialize_vk::serialize(&self.get_app_commitment())
    }

    /// Prepare a task for both execution and proving. For batches, verify each
    /// STARK against the trusted chunk key before constructing the deferral inputs.
    pub fn prepare_task_input(
        &self,
        task: &impl ProvingTask,
    ) -> Result<(StdIn, Vec<DeferralInput>), Error> {
        let mut stdin = task.build_guest_input();
        match (&self.deferral, task.aggregated_proofs()) {
            (None, []) if self.app_config.app_vm_config.deferral.is_none() => Ok((stdin, vec![])),
            (None, _) => Err(Error::GenProof(
                "enable STARK deferral with the trusted child key first".into(),
            )),
            (Some(_), []) => Err(Error::GenProof(
                "batch requires at least one chunk proof".into(),
            )),
            (Some(deferral), proofs) => {
                let inputs = deferral.prepare_input(&mut stdin, proofs)?;
                Ok((stdin, inputs))
            }
        }
    }

    /// Generate and verify a STARK proof for a chunk or batch task.
    #[instrument("Prover::gen_proof_universal", skip_all, fields(task_id = task.identifier()))]
    pub fn gen_proof_universal(&mut self, task: &impl ProvingTask) -> Result<ProofEnum, Error> {
        let (stdin, deferral_inputs) = self.prepare_task_input(task)?;
        Ok(self.prove_stark(stdin, &deferral_inputs)?.into())
    }

    pub fn execute_and_check_with_full_result(
        &self,
        stdin: &StdIn,
    ) -> Result<crate::utils::vm::ExecutionResult, Error> {
        crate::utils::vm::execute_guest(self.get_sdk()?, self.app_exe.clone(), stdin)
            .map_err(|e| Error::GenProof(e.to_string()))
    }

    pub fn execute_and_check(&self, stdin: &StdIn) -> Result<u64, Error> {
        self.execute_and_check_with_full_result(stdin)
            .map(|result| result.total_cycle)
    }

    /// Generate and verify a STARK for a guest without child proofs.
    pub fn gen_proof_stark(&mut self, stdin: StdIn) -> Result<StarkProof, Error> {
        if self.app_config.app_vm_config.deferral.is_some() {
            return Err(Error::GenProof(
                "use gen_proof_universal with the batch task and child proofs".into(),
            ));
        }
        self.prove_stark(stdin, &[])
    }

    fn prove_stark(
        &mut self,
        stdin: StdIn,
        deferral_inputs: &[DeferralInput],
    ) -> Result<StarkProof, Error> {
        let t = std::time::Instant::now();
        let total_cycles = self.execute_and_check(&stdin)?;
        let execution_time_mills = t.elapsed().as_millis() as u64;

        if self.deferral.is_some() {
            // OpenVM 2.0.2 snapshots deferral memory before AppProver resets
            // execution. A reused instance would snapshot the previous final
            // state. Keep the SDK/keys, but start each batch with fresh memory.
            drop(self.stark_prover.take());
            let prover = self
                .get_sdk()?
                .prover(self.app_exe.clone())
                .map_err(|e| Error::Keygen(e.to_string()))?;
            self.stark_prover = OnceLock::from(prover);
        }
        let vk = self.trusted_stark_vk()?;
        let t = std::time::Instant::now();
        let prover = self
            .stark_prover
            .get_mut()
            .expect("initialized STARK prover");
        let (proof, _) = prover
            .prove(stdin, deferral_inputs)
            .map_err(|e| Error::GenProof(e.to_string()))?;
        let proving_time_mills = t.elapsed().as_millis() as u64;
        tracing::info!(%self.prover_name, total_cycles, execution_time_mills, proving_time_mills, "guest STARK proved");

        let proof = StarkProof::from_vm_proof(
            &proof,
            StarkProofStat {
                total_cycles,
                execution_time_mills,
                proving_time_mills,
            },
        )?;
        UniversalVerifier::verify_stark_proof_with_vk(
            &vk,
            &proof,
            &serialize_vk::serialize(&program_commitment(&vk.baseline)),
        )
        .map_err(|e| Error::VerifyProof(e.to_string()))?;
        Ok(proof)
    }
}

/// Create the SDK used to build/transpile guest programs with the same aggregation settings
/// as the application prover.
pub fn build_guest_sdk(
    app_config: AppConfig<SdkVmConfig>,
    deferral: Option<openvm_sdk::prover::DeferralAggProver>,
) -> Result<Sdk, openvm_sdk::SdkError> {
    let mut builder = Sdk::builder()
        .app_config(app_config)
        .agg_params(AggregationSystemParams::default())
        .agg_tree_config(AGG_TREE);
    if let Some(deferral) = deferral {
        builder = builder.deferral_agg_prover(deferral);
    }
    builder.build()
}

fn ensure_key_matches<T: serde::Serialize>(
    actual: &T,
    expected: &T,
    error: &str,
) -> Result<(), Error> {
    let encode = |key: &T| bincode_v1::serialize(key).map_err(|e| Error::Keygen(e.to_string()));
    if encode(actual)? != encode(expected)? {
        return Err(Error::Keygen(error.into()));
    }
    Ok(())
}

fn validate_external_agg_pk(
    agg_pk: &AggProvingKey,
    expected_vk: &VmStarkVerifyingKey,
) -> Result<(), Error> {
    let baseline = &expected_vk.baseline;
    if agg_pk.prefix.leaf.get_vk().pre_hash != baseline.leaf_vk_commit.vk_pre_hash
        || agg_pk.prefix.internal_for_leaf.get_vk().pre_hash
            != baseline.internal_for_leaf_vk_commit.vk_pre_hash
    {
        return Err(Error::Keygen(
            "aggregation proving key prefix does not match the trusted baseline".into(),
        ));
    }
    ensure_key_matches(
        &agg_pk.internal_recursive.get_vk(),
        &expected_vk.mvk,
        "external aggregation proving key does not match the trusted recursive verifying key",
    )
}

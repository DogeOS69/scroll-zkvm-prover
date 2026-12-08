use std::sync::Arc;

use openvm_circuit::arch::{deferral::DeferralState, instructions::DEFERRAL_AS};
use openvm_deferral_circuit::{generate_deferral_results, poseidon2::deferral_poseidon2_chip};
use openvm_sdk::{
    DefaultStarkEngine, DeferralInput, F, StdIn,
    config::{AggregationConfig, AppConfig},
    prover::{DeferralAggProver, MultiDeferralCircuitProver},
};
use openvm_sdk_config::{SdkVmConfig, deferral::SupportedDeferral};
use openvm_stark_sdk::config::{baby_bear_poseidon2::Digest, hook_params_with_100_bits_security};
use openvm_verify_stark_circuit::extension::get_raw_deferral_results;
#[cfg(not(feature = "cuda"))]
use openvm_verify_stark_circuit::prover::{
    DeferredVerifyCpuCircuitProver as VerifyCircuitProver, DeferredVerifyCpuProver as VerifyProver,
};
#[cfg(feature = "cuda")]
use openvm_verify_stark_circuit::prover::{
    DeferredVerifyGpuCircuitProver as VerifyCircuitProver, DeferredVerifyGpuProver as VerifyProver,
};
use scroll_zkvm_types::{
    proof::StarkProof,
    types_agg::NUM_PUBLIC_VALUES,
    utils::serialize_vk,
    zkvm::{VmStarkVerifyingKey, program_commitment},
};
use scroll_zkvm_verifier::verifier::UniversalVerifier;

use crate::Error;

const VERIFY_STARK_INDEX: u32 = 0;

/// Derive the deferral capability shared by the batch build and host prover.
pub fn configure_stark_deferral(
    config: &mut AppConfig<SdkVmConfig>,
    child: &VmStarkVerifyingKey,
) -> Result<DeferralAggProver, Error> {
    let baseline = &child.baseline;
    if baseline.num_user_pvs != NUM_PUBLIC_VALUES || baseline.expected_def_hook_commit.is_some() {
        return Err(Error::Keygen(
            "batch deferral requires a chunk key with 32 public values and no deferrals".into(),
        ));
    }
    if baseline.internal_recursive_vk_commit.vk_pre_hash != child.mvk.pre_hash {
        return Err(Error::Keygen(
            "child recursive key does not match the trusted baseline".into(),
        ));
    }
    let agg_config = AggregationConfig::default();
    let verify = VerifyProver::new::<DefaultStarkEngine>(
        Arc::new(child.mvk.clone()),
        baseline.internal_recursive_vk_commit.cached_commit.into(),
        agg_config.params.internal.clone(),
        baseline.memory_dimensions,
        baseline.num_user_pvs,
        baseline.expected_def_hook_commit.map(Into::into),
        VERIFY_STARK_INDEX as usize,
    );
    let multi = MultiDeferralCircuitProver::new(
        VerifyCircuitProver::new(verify),
        agg_config.clone(),
        hook_params_with_100_bits_security(),
    );
    let derived = multi.make_config(vec![SupportedDeferral::VerifyStark]);
    if let Some(existing) = &config.app_vm_config.deferral {
        if existing.circuits != derived.circuits {
            return Err(Error::Keygen(
                "trusted child key does not match the guest deferral config".into(),
            ));
        }
    }
    let memory = &config.app_vm_config.system.config.memory_config;
    if !memory
        .addr_spaces
        .get(DEFERRAL_AS as usize)
        .is_some_and(|space| space.num_cells > 0)
    {
        return Err(Error::Keygen(
            "batch VM configuration has no deferral address space".into(),
        ));
    }
    config.app_vm_config.deferral = Some(derived);
    Ok(DeferralAggProver::new(agg_config, Arc::new(multi)))
}

pub(super) struct StarkDeferral {
    child: VmStarkVerifyingKey,
    child_commit: Vec<u8>,
    cached_commit: Digest,
    prover: DeferralAggProver,
}

impl StarkDeferral {
    pub(super) fn new(
        config: &mut AppConfig<SdkVmConfig>,
        child: VmStarkVerifyingKey,
    ) -> Result<Self, Error> {
        let child_commit = serialize_vk::serialize(&program_commitment(&child.baseline));
        let prover = configure_stark_deferral(config, &child)?;
        let cached_commit = config.app_vm_config.deferral.as_ref().unwrap().circuits[0]
            .commit
            .into();
        Ok(Self {
            child,
            child_commit,
            cached_commit,
            prover,
        })
    }

    pub(super) fn agg_prover(&self) -> DeferralAggProver {
        DeferralAggProver {
            multi_deferral_circuit_prover: self.prover.multi_deferral_circuit_prover.clone(),
            agg_prover: self.prover.agg_prover.clone(),
        }
    }

    pub(super) fn hook_commit(&self) -> Digest {
        self.prover.def_hook_commit()
    }

    pub(super) fn prepare_input(
        &self,
        stdin: &mut StdIn,
        proofs: &[StarkProof],
    ) -> Result<Vec<DeferralInput>, Error> {
        let proofs = proofs
            .iter()
            .map(|proof| {
                UniversalVerifier::decode_and_verify(&self.child, proof, &self.child_commit)
                    .map_err(|e| Error::VerifyProof(format!("chunk proof: {e}")))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let raw = get_raw_deferral_results(&self.child, &proofs, self.cached_commit)
            .map_err(|e| Error::VerifyProof(e.to_string()))?;
        let commits =
            raw.iter()
                .map(|entry| {
                    entry.input.as_slice().try_into().map_err(|_| {
                        Error::GenProof("invalid verify-STARK input commitment".into())
                    })
                })
                .collect::<Result<Vec<[u8; 32]>, _>>()?;
        stdin.write(&commits);
        stdin.deferrals = vec![DeferralState::new(generate_deferral_results(
            raw,
            VERIFY_STARK_INDEX,
            &deferral_poseidon2_chip::<F>(),
        ))];
        Ok(vec![DeferralInput::from_inputs(&proofs)])
    }
}

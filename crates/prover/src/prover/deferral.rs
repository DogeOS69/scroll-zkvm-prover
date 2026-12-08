use std::sync::Arc;

use openvm_circuit::arch::{
    DEFAULT_DEFERRAL_ADDR_SPACE_CELLS, MemoryCellType, deferral::DeferralState,
    instructions::DEFERRAL_AS,
};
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

fn configure_deferral_memory(config: &mut SdkVmConfig) -> Result<(), Error> {
    let released_config = config.deferral.is_some();
    let space = config
        .system
        .config
        .memory_config
        .addr_spaces
        .get_mut(DEFERRAL_AS as usize)
        .ok_or_else(|| {
            Error::Keygen("batch VM configuration has no deferral address space".into())
        })?;
    if space.layout != MemoryCellType::field32() {
        return Err(Error::Keygen(
            "batch VM deferral memory must use 32-bit field cells".into(),
        ));
    }
    // Deserializing the source TOML without a deferral extension clears this slot.
    // Use OpenVM's default reservation when deriving a new release configuration.
    if !released_config && space.num_cells == 0 {
        space.num_cells = DEFAULT_DEFERRAL_ADDR_SPACE_CELLS;
    }
    if space.num_cells != DEFAULT_DEFERRAL_ADDR_SPACE_CELLS {
        return Err(Error::Keygen(format!(
            "batch VM deferral memory has {} cells; expected {}",
            space.num_cells, DEFAULT_DEFERRAL_ADDR_SPACE_CELLS
        )));
    }
    Ok(())
}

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
    configure_deferral_memory(&mut config.app_vm_config)?;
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
        // Fold the verify circuit's child-VK PCS commitment into each input. The
        // VM config's circuit commitment authenticates the entire aggregation
        // chain and is a different value.
        let cached_commit = prover.multi_deferral_circuit_prover.single_circuit_provers
            [VERIFY_STARK_INDEX as usize]
            .def_circuit_prover
            .cached_commits()[0]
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

#[cfg(test)]
mod tests {
    use super::*;
    use openvm_circuit::arch::instructions::{
        LocalOpcode, SystemOpcode, exe::VmExe, instruction::Instruction, program::Program,
    };
    use openvm_sdk_config::deferral::DeferralConfig;
    use openvm_stark_sdk::config::{DEFAULT_APP_L_SKIP, app_params_with_100_bits_security};

    fn batch_source_config() -> AppConfig<SdkVmConfig> {
        toml::from_str(include_str!("../../../circuits/batch-circuit/openvm.toml")).unwrap()
    }

    #[test]
    fn deferral_input_uses_child_vk_pcs_commit_not_circuit_chain_commit() {
        // Keygen only: a one-instruction host fixture needs no guest compiler or proof.
        let sdk = crate::build_guest_sdk(
            AppConfig::riscv32(app_params_with_100_bits_security(DEFAULT_APP_L_SKIP + 11)),
            None,
        )
        .unwrap();
        let exe = VmExe::new(Program::<F>::from_instructions(&[Instruction::from_isize(
            SystemOpcode::TERMINATE.global_opcode(),
            0,
            0,
            0,
            0,
            0,
        )]));
        let child_prover = sdk.prover(Arc::new(exe)).unwrap();
        let child = VmStarkVerifyingKey {
            mvk: sdk.agg_vk().as_ref().clone(),
            baseline: child_prover.generate_baseline(),
        };
        // Independently obtain the PCS commitment from the child's recursive
        // prover, whose VK is consumed by the verify-STARK deferral circuit.
        let expected = child_prover
            .agg_prover
            .internal_recursive_prover
            .get_self_vk_pcs_data()
            .unwrap()
            .commitment;
        let mut config = batch_source_config();
        let deferral = StarkDeferral::new(&mut config, child).unwrap();
        let circuit_commit: Digest = config.app_vm_config.deferral.unwrap().circuits[0]
            .commit
            .into();
        assert_ne!(
            expected, circuit_commit,
            "the two commitment types must differ"
        );
        assert_eq!(deferral.cached_commit, expected);
    }

    #[test]
    fn batch_source_reserves_deferral_memory_that_survives_release_roundtrip() {
        let mut config = batch_source_config();
        let index = DEFERRAL_AS as usize;
        assert_eq!(
            config.app_vm_config.as_ref().memory_config.addr_spaces[index].num_cells,
            0
        );

        configure_deferral_memory(&mut config.app_vm_config).unwrap();
        // Model the presence of an extension without generating STARK keys in a layout test.
        config.app_vm_config.deferral = Some(DeferralConfig::new(vec![]));
        let mut loaded: AppConfig<SdkVmConfig> =
            toml::from_str(&toml::to_string(&config).unwrap()).unwrap();
        let before = loaded.app_vm_config.as_ref().memory_config.addr_spaces[index];
        assert_eq!(before.num_cells, DEFAULT_DEFERRAL_ADDR_SPACE_CELLS);
        configure_deferral_memory(&mut loaded.app_vm_config).unwrap();
        let after = loaded.app_vm_config.as_ref().memory_config.addr_spaces[index];
        assert_eq!(before.num_cells, after.num_cells);
        assert_eq!(before.layout, after.layout);
    }

    #[test]
    fn release_config_with_missing_or_wrong_deferral_memory_is_rejected() {
        let mut config = batch_source_config().app_vm_config;
        configure_deferral_memory(&mut config).unwrap();
        config.deferral = Some(DeferralConfig::new(vec![]));
        let index = DEFERRAL_AS as usize;
        let memory = &mut config.system.config.memory_config;
        memory.addr_spaces[index].num_cells = 0;
        assert!(configure_deferral_memory(&mut config).is_err());
        assert_eq!(
            config.as_ref().memory_config.addr_spaces[index].num_cells,
            0
        );

        let space = &mut config.system.config.memory_config.addr_spaces[index];
        space.num_cells = DEFAULT_DEFERRAL_ADDR_SPACE_CELLS;
        space.layout = MemoryCellType::U8;
        assert!(configure_deferral_memory(&mut config).is_err());

        config
            .system
            .config
            .memory_config
            .addr_spaces
            .truncate(index);
        assert!(configure_deferral_memory(&mut config).is_err());
    }
}

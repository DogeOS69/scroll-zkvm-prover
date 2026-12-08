use openvm_sdk::commit::AppExecutionCommit;
use openvm_sdk::keygen::AggVerifyingKey;
use openvm_sdk::{Sdk, commit::CommitBytes};
use scroll_zkvm_types::{proof::StarkProof, utils::serialize_vk};
use std::path::Path;

pub use scroll_zkvm_types::zkvm::AGG_STARK_PROVING_KEY;

pub struct UniversalVerifier {
    pub loaded_agg_vk: AggVerifyingKey,
}

impl UniversalVerifier {
    pub fn verify_stark_proof_with_vk(
        agg_stark_vk: &AggVerifyingKey,
        stark_proof: &StarkProof,
        vk: &[u8],
    ) -> eyre::Result<()> {
        let prog_commit = serialize_vk::deserialize(vk);

        use openvm_continuations::verifier::internal::types::VmStarkProof;
        let vm_stark_proof = VmStarkProof {
            inner: stark_proof.proofs[0].clone(),
            user_public_values: stark_proof.public_values.clone(),
        };
        let expected_app_commit = AppExecutionCommit {
            app_exe_commit: CommitBytes::from_u32_digest(&prog_commit.exe),
            app_vm_commit: CommitBytes::from_u32_digest(&prog_commit.vm),
        };
        Sdk::verify_proof(agg_stark_vk, expected_app_commit, &vm_stark_proof)?;

        Ok(())
    }

    /// Load `root_verifier_vk`, falling back to the lazy aggregation key if unavailable.
    pub fn setup<P: AsRef<Path>>(path_verifier: P) -> eyre::Result<Self> {
        let path_agg_vk = path_verifier.as_ref().join("root_verifier_vk");

        let loaded_agg_vk = openvm_sdk::fs::read_object_from_file(path_agg_vk).unwrap_or_else(
            |_|{
                tracing::warn!("root_Verifier_vk is not avaliable in disk, try to calculate it on-the-fly, which may be time consuming ...");
                AGG_STARK_PROVING_KEY.get_agg_vk()
            }
        );

        Ok(Self { loaded_agg_vk })
    }

    pub fn verify_stark_proof(&self, stark_proof: &StarkProof, vk: &[u8]) -> eyre::Result<()> {
        Self::verify_stark_proof_with_vk(&self.loaded_agg_vk, stark_proof, vk)
    }
}

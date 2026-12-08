use openvm_recursion_circuit::utils::poseidon2_hash_slice;
use openvm_stark_sdk::openvm_stark_backend::p3_field::PrimeField32;
pub use openvm_verify_stark_host::vk::{VerificationBaseline, VmStarkVerifyingKey};

use crate::types_agg::ProgramCommitment;

/// Derive the same executable and VM digests as OpenVM's StarkProver.
/// The VM digest covers the three prefix VK commits. The full baseline is
/// still necessary to verify the recursion and deferral commitments and the
/// Merkle openings for the public values.
pub fn program_commitment(baseline: &VerificationBaseline) -> ProgramCommitment {
    let app = baseline.app_vk_commit;
    let leaf = baseline.leaf_vk_commit;
    let internal = baseline.internal_for_leaf_vk_commit;
    let components = [
        app.cached_commit,
        app.vk_pre_hash,
        leaf.cached_commit,
        leaf.vk_pre_hash,
        internal.cached_commit,
        internal.vk_pre_hash,
    ];
    let vm = poseidon2_hash_slice(components.as_flattened()).0;
    ProgramCommitment {
        exe: baseline.app_exe_commit.map(|f| f.as_canonical_u32()),
        vm: vm.map(|f| f.as_canonical_u32()),
    }
}

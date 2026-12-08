use eyre::{Result, bail, ensure};
use openvm_verify_stark_host::{
    VmStarkProof, verify_vm_stark_proof_decoded, vk::read_vk_from_file,
};
use scroll_zkvm_types::{
    proof::StarkProof, types_agg::NUM_PUBLIC_VALUES, utils::serialize_vk, zkvm::program_commitment,
};
use std::{collections::HashMap, path::Path};

pub use scroll_zkvm_types::zkvm::VmStarkVerifyingKey;

/// Verifies STARKs against program-specific, trusted OpenVM 2 verification assets.
pub struct UniversalVerifier {
    keys: HashMap<Vec<u8>, VmStarkVerifyingKey>,
}

impl UniversalVerifier {
    pub fn verify_stark_proof_with_vk(
        trusted_key: &VmStarkVerifyingKey,
        stark_proof: &StarkProof,
        vk: &[u8],
    ) -> Result<()> {
        Self::decode_and_verify(trusted_key, stark_proof, vk)?;
        Ok(())
    }

    /// Verify before making a decoded proof available to the deferral pipeline.
    pub fn decode_and_verify(
        trusted_key: &VmStarkVerifyingKey,
        stark_proof: &StarkProof,
        vk: &[u8],
    ) -> Result<VmStarkProof> {
        ensure!(
            vk == serialize_vk::serialize(&program_commitment(&trusted_key.baseline)),
            "STARK executable or VM commitment does not match the trusted verification key"
        );
        let proof = stark_proof.decode()?;
        ensure!(
            trusted_key.baseline.num_user_pvs == NUM_PUBLIC_VALUES
                && proof.user_pvs_proof.public_values.len() == NUM_PUBLIC_VALUES
                && proof.user_pvs_proof.public_values.iter().all(|&value| {
                    use openvm_stark_backend::p3_field::PrimeField32;
                    u8::try_from(value.as_canonical_u32()).is_ok()
                }),
            "expected a 32-byte public-input digest"
        );
        verify_vm_stark_proof_decoded(trusted_key, &proof)?;
        Ok(proof)
    }

    /// Load the chunk and/or batch verification assets from a trusted release directory.
    pub fn setup(path_verifier: impl AsRef<Path>) -> Result<Self> {
        let mut keys = HashMap::new();
        for circuit in ["chunk", "batch"] {
            let path = path_verifier.as_ref().join(format!("{circuit}_stark.vk"));
            if path.try_exists()? {
                let key = read_vk_from_file(path)?;
                let commitment = serialize_vk::serialize(&program_commitment(&key.baseline));
                ensure!(
                    keys.insert(commitment, key).is_none(),
                    "duplicate STARK program commitments"
                );
            }
        }
        if keys.is_empty() {
            bail!(
                "no OpenVM 2 STARK verification keys at {}",
                path_verifier.as_ref().display()
            );
        }
        Ok(Self { keys })
    }

    pub fn verify_stark_proof(&self, stark_proof: &StarkProof, vk: &[u8]) -> Result<()> {
        let trusted_key = self
            .keys
            .get(vk)
            .ok_or_else(|| eyre::eyre!("unknown STARK program commitment"))?;
        Self::verify_stark_proof_with_vk(trusted_key, stark_proof, vk)
    }
}

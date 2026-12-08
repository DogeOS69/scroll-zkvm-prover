use crate::utils::{as_base64, vec_as_base64};
use openvm_sdk::F;
use openvm_stark_sdk::openvm_stark_backend::{
    codec::{Decode, Encode},
    p3_field::PrimeField32,
};
use openvm_verify_stark_host::VmStarkProof;
use serde::{Deserialize, Serialize};
use std::io::{self, Cursor};

pub use openvm_sdk::types::VersionedVmStarkProof as OpenVmVersionedVmStarkProof;

#[derive(Clone, Serialize, Deserialize, Default)]
pub struct StarkProofStat {
    pub total_cycles: u64,
    pub execution_time_mills: u64,
    pub proving_time_mills: u64,
}

#[derive(Clone, Serialize, Deserialize)]
enum StarkProofVersion {
    #[serde(rename = "openvm-2.0")]
    OpenVm2,
}

/// An OpenVM 2 STARK proof with Merkle openings for its public values and deferrals.
/// The verifier takes its baseline from trusted assets.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StarkProof {
    version: StarkProofVersion,
    #[serde(with = "vec_as_base64")]
    proof: Vec<u8>,
    /// Public values for callers that build witnesses. Verification checks these
    /// against the values authenticated by the proof.
    #[serde(with = "as_base64")]
    pub public_values: Vec<F>,
    #[serde(default)]
    pub stat: StarkProofStat,
}

impl StarkProof {
    pub fn from_vm_proof(proof: &VmStarkProof, stat: StarkProofStat) -> io::Result<Self> {
        Ok(Self {
            version: StarkProofVersion::OpenVm2,
            proof: proof.encode_to_vec()?,
            public_values: proof.user_pvs_proof.public_values.clone(),
            stat,
        })
    }

    /// Decode the proof and check the public values carried in the envelope.
    /// Cryptographic verification still requires a trusted verifying key.
    pub fn decode(&self) -> io::Result<VmStarkProof> {
        let mut reader = Cursor::new(&self.proof);
        let proof = VmStarkProof::decode(&mut reader)?;
        if reader.position() != self.proof.len() as u64 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "trailing STARK proof data",
            ));
        }
        if proof.user_pvs_proof.public_values != self.public_values {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "STARK public values mismatch",
            ));
        }
        Ok(proof)
    }
}

impl TryFrom<OpenVmVersionedVmStarkProof> for StarkProof {
    type Error = io::Error;

    fn try_from(proof: OpenVmVersionedVmStarkProof) -> io::Result<Self> {
        if proof.version != "v2.0" {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "expected OpenVM v2.0 proof",
            ));
        }
        Self::from_vm_proof(&proof.try_into()?, StarkProofStat::default())
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ProofEnum {
    Stark(StarkProof),
}

impl From<StarkProof> for ProofEnum {
    fn from(proof: StarkProof) -> Self {
        Self::Stark(proof)
    }
}

impl ProofEnum {
    pub fn as_stark_proof(&self) -> Option<&StarkProof> {
        let Self::Stark(proof) = self;
        Some(proof)
    }

    pub fn into_stark_proof(self) -> Option<StarkProof> {
        let Self::Stark(proof) = self;
        Some(proof)
    }

    pub fn public_values(&self) -> Vec<u32> {
        let Self::Stark(proof) = self;
        proof
            .public_values
            .iter()
            .map(|x| x.as_canonical_u32())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn legacy_and_wrong_version_proofs_are_rejected() {
        for payload in [
            json!({"proofs": "AAAAAAAAAAA=", "public_values": "AAAAAAAAAAA="}),
            json!({"proof": "AQID", "instances": ""}),
            json!({"version": "openvm-1.7", "proof": "AQID", "public_values": "AAAAAAAAAAA="}),
            json!({
                "version": "openvm-2.0", "proof": "AQID", "public_values": "AAAAAAAAAAA=",
                "baseline": {}
            }),
        ] {
            assert!(serde_json::from_value::<ProofEnum>(payload).is_err());
        }
    }

    #[test]
    fn malformed_v2_proof_cannot_be_decoded() {
        let proof: ProofEnum = serde_json::from_value(json!({
            "version": "openvm-2.0", "proof": "", "public_values": "AAAAAAAAAAA="
        }))
        .unwrap();
        assert!(proof.as_stark_proof().unwrap().decode().is_err());
    }
}

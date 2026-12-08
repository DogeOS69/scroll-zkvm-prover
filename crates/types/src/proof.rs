use crate::utils::as_base64;
use openvm_sdk::SC;
use openvm_sdk::codec::Decode;
use openvm_stark_sdk::{
    openvm_stark_backend::{p3_field::PrimeField32, proof::Proof},
    p3_baby_bear::BabyBear,
};
use serde::{Deserialize, Serialize};
use std::io;
use std::io::Cursor;

/// Stat for the insight of stark proofing
#[derive(Clone, Serialize, Deserialize, Default)]
pub struct StarkProofStat {
    /// total cycles
    pub total_cycles: u64,
    /// exec time
    pub execution_time_mills: u64,
    /// proving time
    pub proving_time_mills: u64,
}

/// Root STARK proof with the legacy base64 serialization.
#[derive(Clone, Serialize, Deserialize)]
pub struct StarkProof {
    /// The proofs. The length is always 1
    /// Vec is used for old data compatibility.
    #[serde(with = "as_base64")]
    pub proofs: Vec<Proof<SC>>,
    /// The public values for the proof.
    #[serde(with = "as_base64")]
    pub public_values: Vec<BabyBear>,
    //pub exe_commitment: [u32; 8],
    //pub vm_commitment: [u32; 8],
    #[serde(default)]
    pub stat: StarkProofStat,
}

/// Helper proof type to be compatible with the old encoding dispatched from coordinator
#[derive(Clone, Serialize, Deserialize)]
pub struct VmInternalStarkProof {
    pub proofs: Vec<Proof<SC>>,
    pub public_values: Vec<BabyBear>,
}

pub use openvm_sdk::types::VersionedVmStarkProof as OpenVmVersionedVmStarkProof;

impl TryFrom<OpenVmVersionedVmStarkProof> for StarkProof {
    type Error = io::Error;

    fn try_from(proof: OpenVmVersionedVmStarkProof) -> io::Result<Self> {
        let inner_proof = Proof::<SC>::decode_from_bytes(&proof.proof)?;
        let mut pv_reader = Cursor::new(proof.user_public_values);
        // decode_vec is not pub so we have to use the detail inside it ...
        let len = usize::decode(&mut pv_reader)?;
        let mut public_values = Vec::with_capacity(len);

        for _ in 0..len {
            public_values.push(BabyBear::decode(&mut pv_reader)?);
        }

        Ok(Self {
            proofs: vec![inner_proof],
            public_values,
            stat: Default::default(),
        })
    }
}

/// STARK proofs used by the chunk and batch proving layers.
#[derive(Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ProofEnum {
    /// Represents a STARK proof used for intermediary layers, i.e. chunk and batch.
    Stark(StarkProof),
}

impl From<StarkProof> for ProofEnum {
    fn from(value: StarkProof) -> Self {
        Self::Stark(value)
    }
}

impl ProofEnum {
    /// Get the stark proof as reference.
    pub fn as_stark_proof(&self) -> Option<&StarkProof> {
        match self {
            Self::Stark(proof) => Some(proof),
        }
    }

    /// Consumes the proof enum and returns the contained root proof.
    pub fn into_stark_proof(self) -> Option<StarkProof> {
        match self {
            Self::Stark(proof) => Some(proof),
        }
    }

    /// Derive public inputs from the proof.
    pub fn public_values(&self) -> Vec<u32> {
        match self {
            Self::Stark(stark_proof) => stark_proof
                .public_values
                .iter()
                .map(|x| x.as_canonical_u32())
                .collect::<Vec<u32>>(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::{Engine, prelude::BASE64_STANDARD};
    use serde_json::json;

    // Empty proof lists are used only to test the wire format; these are not valid proofs.
    const LEGACY_STARK_JSON: &str = r#"{"proofs":"AAAAAAAAAAA=","public_values":"BAAAAAAAAAAAAAAA/v//D+H9/3cDAABo","stat":{"total_cycles":123,"execution_time_mills":4,"proving_time_mills":5}}"#;

    #[test]
    fn stark_json_roundtrip_and_public_values() {
        let public_values = [0, 1, 255, 2_013_265_920];
        let stark = StarkProof {
            proofs: Vec::new(),
            public_values: public_values.into_iter().map(BabyBear::new).collect(),
            stat: StarkProofStat {
                total_cycles: 123,
                execution_time_mills: 4,
                proving_time_mills: 5,
            },
        };
        let proof = ProofEnum::from(stark);
        // Pin the existing untagged JSON and base64/bincode field encodings.
        assert_eq!(serde_json::to_string(&proof).unwrap(), LEGACY_STARK_JSON);

        let decoded: ProofEnum = serde_json::from_str(LEGACY_STARK_JSON).unwrap();
        assert_eq!(decoded.public_values(), public_values);
        let borrowed = decoded.as_stark_proof().unwrap();
        assert!(borrowed.proofs.is_empty());
        assert_eq!(borrowed.stat.total_cycles, 123);
        assert_eq!(borrowed.stat.execution_time_mills, 4);
        assert_eq!(borrowed.stat.proving_time_mills, 5);
        let owned = decoded.into_stark_proof().unwrap();
        assert_eq!(serde_json::to_string(&owned).unwrap(), LEGACY_STARK_JSON);
    }

    #[test]
    fn legacy_stark_json_without_stats_defaults_to_zero() {
        let mut legacy: serde_json::Value = serde_json::from_str(LEGACY_STARK_JSON).unwrap();
        legacy.as_object_mut().unwrap().remove("stat");
        let decoded: ProofEnum = serde_json::from_value(legacy).unwrap();
        assert_eq!(decoded.public_values(), [0, 1, 255, 2_013_265_920]);
        let stat = &decoded.as_stark_proof().unwrap().stat;
        assert_eq!(stat.total_cycles, 0);
        assert_eq!(stat.execution_time_mills, 0);
        assert_eq!(stat.proving_time_mills, 0);
    }

    #[test]
    fn former_evm_json_is_rejected() {
        // Former EvmProof fields: raw proof bytes and 46 flattened scalar instances,
        // each encoded as base64. Neither payload may be accepted as a STARK proof.
        for legacy in [
            json!({"proof": "", "instances": ""}),
            json!({
                "proof": "AQID",
                "instances": BASE64_STANDARD.encode([0u8; 46 * 32]),
            }),
        ] {
            assert!(serde_json::from_value::<ProofEnum>(legacy.clone()).is_err());
            assert!(serde_json::from_value::<StarkProof>(legacy).is_err());
        }
    }
}

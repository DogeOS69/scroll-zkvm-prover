use openvm_sdk::StdIn;
use scroll_zkvm_types::proof::StarkProof;
use scroll_zkvm_types::{public_inputs::ForkName, task::ProvingTask as UniversalProvingTask};

/// Every proving task must have an identifier. The identifier will be appended to a prefix while
/// storing/reading proof to/from disc.
/// Every proving task must have an identifier. The identifier will be appended to a prefix while
/// storing/reading proof to/from disc.
pub trait ProvingTask: serde::de::DeserializeOwned {
    fn identifier(&self) -> String;

    fn build_guest_input_inner(&self, stdin: &mut StdIn);

    /// Child proofs for deferred STARK verification in the parent VM.
    fn aggregated_proofs(&self) -> &[StarkProof] {
        &[]
    }

    /// Build the witness portion of stdin. Use Prover::prepare_task_input for batch execution.
    fn build_guest_input(&self) -> StdIn {
        let mut stdin = StdIn::default();
        self.build_guest_input_inner(&mut stdin);
        stdin
    }

    fn fork_name(&self) -> ForkName;
}

impl ProvingTask for UniversalProvingTask {
    fn identifier(&self) -> String {
        self.identifier.clone()
    }

    fn build_guest_input_inner(&self, stdin: &mut StdIn) {
        for witness in &self.serialized_witness {
            stdin.write_bytes(witness);
        }
    }

    fn aggregated_proofs(&self) -> &[StarkProof] {
        &self.aggregated_proofs
    }

    fn fork_name(&self) -> ForkName {
        ForkName::from(self.fork_name.as_str())
    }
}

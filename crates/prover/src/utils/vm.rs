use openvm_sdk::{Sdk, SdkError, StdIn, types::ExecutableFormat};

pub struct ExecutionResult {
    pub total_cycle: u64,
    pub public_values: Vec<u8>,
}

pub fn execute_guest(
    sdk: &Sdk,
    exe: impl Into<ExecutableFormat>,
    inputs: &StdIn,
) -> Result<ExecutionResult, SdkError> {
    let (public_values, segments) = sdk.execute_metered(exe, inputs.clone())?;
    if public_values.iter().all(|&value| value == 0) {
        return Err(SdkError::Other(eyre::eyre!(
            "guest public values are all zero"
        )));
    }
    Ok(ExecutionResult {
        total_cycle: segments.iter().map(|segment| segment.num_insns).sum(),
        public_values,
    })
}

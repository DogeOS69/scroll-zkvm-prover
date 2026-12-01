//! Helpers shared by the guest integration tests.

use openvm_sdk::StdIn;
use scroll_zkvm_prover::Prover;
use scroll_zkvm_types::version::Version;
use std::sync::{Arc, Mutex};

/// The message a guest panics with when it is given a version before TsukiV2.
pub fn before_tsuki_v2_message(version_byte: u8) -> String {
    let min_version = Version::tsuki_v2().as_version_byte();
    format!(
        "unsupported version byte {version_byte}: TsukiV2 (version byte {min_version}) or later is required"
    )
}

/// Executes the guest and returns the result together with everything the guest printed.
///
/// A guest panic reaches the host only as a failed execution; its message is printed by the VM.
/// Capturing that output is how a test tells one refusal from another.
pub fn execute_capturing_output(prover: &Prover, stdin: &StdIn) -> (Result<u64, String>, String) {
    let output = Arc::new(Mutex::new(Vec::new()));
    let previous = std::io::set_output_capture(Some(output.clone()));
    let result = prover.execute_and_check(stdin).map_err(|e| e.to_string());
    std::io::set_output_capture(previous);
    let output = String::from_utf8_lossy(&output.lock().unwrap()).into_owned();
    (result, output)
}

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AxiomProgram {
    program_id: String,
    config_id: String,
}

impl AxiomProgram {
    /// Use the program and configuration IDs registered for the rebuilt OpenVM program.
    pub fn new<P: Into<String>, C: Into<String>>(program_id: P, config_id: C) -> Self {
        Self {
            program_id: program_id.into(),
            config_id: config_id.into(),
        }
    }

    pub fn program_id(&self) -> &str {
        &self.program_id
    }

    pub fn config_id(&self) -> &str {
        &self.config_id
    }
}

//! The JSON Schemas of the public contracts, one per contract and major version: the files
//! `contracts/` holds for tools built apart from Coflight, and what `coflight schema` prints.

use crate::{BranchFacts, PublishReport, RepoContract, RoadmapItems, ValidationReport, WorkReport};

/// A public contract's JSON Schema, with the file name it is published under.
pub struct ContractSchema {
    /// The file name, such as `coflight-toml.v0.schema.json`.
    pub file: String,
    /// The schema.
    pub schema: schemars::Schema,
}

impl ContractSchema {
    /// The schema as its file holds it: pretty-printed JSON with its keys sorted, ending in a
    /// newline.
    ///
    /// # Errors
    ///
    /// Returns the error when the schema cannot be written as JSON.
    pub fn text(&self) -> Result<String, serde_json::Error> {
        serde_json::to_value(&self.schema)
            .and_then(|value| serde_json::to_string_pretty(&value))
            .map(|text| text + "\n")
    }
}

/// Every public contract's schema.
#[must_use]
pub fn schemas() -> Vec<ContractSchema> {
    vec![
        ContractSchema {
            file: RepoContract::schema_file(),
            schema: RepoContract::schema(),
        },
        ContractSchema {
            file: RoadmapItems::schema_file(),
            schema: RoadmapItems::schema(),
        },
        ContractSchema {
            file: BranchFacts::schema_file(),
            schema: BranchFacts::schema(),
        },
        ContractSchema {
            file: PublishReport::schema_file(),
            schema: PublishReport::schema(),
        },
        ContractSchema {
            file: WorkReport::schema_file(),
            schema: WorkReport::schema(),
        },
        ContractSchema {
            file: ValidationReport::schema_file(),
            schema: ValidationReport::schema(),
        },
    ]
}

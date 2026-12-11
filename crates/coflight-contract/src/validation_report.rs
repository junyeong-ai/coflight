use schemars::JsonSchema;
use serde::Serialize;

use crate::Problem;

/// What `coflight validate <FILE> --format json` prints on its standard output: whether Coflight
/// takes the document on its standard input as it reads the format `FILE` names, and every rule the
/// document breaks. A call that names a format `coflight validate` does not judge prints nothing
/// here and says why on its standard error. The exit status is 0 when Coflight takes the document,
/// and 1 otherwise.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[schemars(title = "Coflight validation report")]
pub struct ValidationReport {
    /// The version of this format.
    #[schemars(extend("const" = 1))]
    pub version: i64,
    /// What the judgement found.
    #[serde(flatten)]
    pub outcome: ValidationOutcome,
}

impl ValidationReport {
    /// The format version, which names the rendered schema.
    pub const VERSION: i64 = 1;

    /// The report of `outcome`.
    #[must_use]
    pub fn new(outcome: ValidationOutcome) -> Self {
        Self {
            version: Self::VERSION,
            outcome,
        }
    }

    /// The JSON Schema of the report, for the tools that read it.
    #[must_use]
    pub fn schema() -> schemars::Schema {
        schemars::schema_for!(Self)
    }

    /// The file name its schema is published under, in `contracts/`.
    #[must_use]
    pub fn schema_file() -> String {
        format!("coflight-validate.v{}.schema.json", Self::VERSION)
    }
}

/// What the judgement found, by `outcome`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum ValidationOutcome {
    /// Coflight takes the document.
    Taken,
    /// Coflight refuses the document.
    Refused {
        /// Every rule it breaks, the rules of each entry of the document's list together, in the
        /// list's order.
        #[schemars(length(min = 1))]
        problems: Vec<Problem>,
    },
    /// The document could not be judged, as when the `coflight.toml` whose prefixes planned scopes
    /// are judged by cannot be read.
    Failed {
        /// Why.
        #[schemars(length(min = 1))]
        error: String,
    },
}

//! The caller is established by the host, never supplied in action arguments.
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Surface {
    /// The public engine API. Restricted clients apply their own grants first.
    Public,
    WordPane,
    /// A native shell on its own session.
    Shell,
}

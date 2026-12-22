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

/// How to complete an action. The handler owns the actual proof (such as
/// the token for an unchanged preview), never a caller-supplied boolean.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Confirmation {
    Direct,
    /// The request selects a step, such as preview, apply or undo.
    Review,
    /// The shell must acknowledge the native write on the original turn.
    Held,
}

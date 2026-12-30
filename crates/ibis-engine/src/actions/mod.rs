//! Product actions and their existing execution paths. A public action uses
//! the typed engine handler. A shell action stays on its owning connection,
//! including that connection's revision checks and held delivery grants.
pub(crate) mod home;
pub use crate::method::ActionId;
use crate::{Cancellation, DispatchResult, Engine, Method, ShellMethod};
use ibis_core::contract::actions::Surface;
use ibis_core::contract::{EngineError, ErrorCode};
use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Route {
    Public(Method),
    Shell(ShellMethod),
}

/// Which grant an agent adapter must check. Only the adapter's restricted
/// input is exposed, never the underlying method as a general RPC endpoint.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentAccess {
    Search,
    Attachments,
    /// The person's own marks and comments, on top of `Attachments`.
    Highlights,
    Online,
}

#[derive(Debug, Clone, Copy)]
pub struct ActionSpec {
    pub route: Route,
    pub agent: Option<AgentAccess>,
}

impl ActionSpec {
    /// Check the caller before decoding any parameters. Client-specific grants
    /// and the handler's checks on the actual arguments still apply. For example
    /// a lookup of a pasted citation requires no online permission.
    pub fn eligible(self, surface: Surface) -> Result<(), ErrorCode> {
        match (self.route, surface) {
            (Route::Public(method), _) if !method.offered() => Err(ErrorCode::Usage),
            (Route::Public(_), Surface::Public) | (Route::Shell(_), Surface::Shell) => Ok(()),
            (Route::Public(method), Surface::WordPane) if method.word_pane() => Ok(()),
            _ => Err(ErrorCode::Usage),
        }
    }
}

impl Engine {
    /// Run on the public engine only. A shell route always requires a Connection.
    pub fn run_action(
        &self,
        surface: Surface,
        id: ActionId,
        args: &Value,
        cancel: &Cancellation,
    ) -> Result<DispatchResult, EngineError> {
        let spec = id.spec();
        spec.eligible(surface)?;
        let Route::Public(method) = spec.route else {
            return Err(ErrorCode::Usage.into());
        };
        self.dispatch(method, args, cancel)
    }
}

#[cfg(test)]
mod tests;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckInput {
    Identifier,
    Url,
    Library,
}

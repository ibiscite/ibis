//! Product actions and their existing execution paths. A public action uses
//! the typed engine handler. A shell action stays on its owning connection,
//! including that connection's revision checks and held delivery grants.
pub(crate) mod home;
pub use crate::method::ActionId;
use crate::{Cancellation, DispatchResult, Engine, Method, ShellMethod, Turn, keys};
use ibis_core::contract::actions::{Confirmation, Surface};
use ibis_core::contract::picker::PickerActionId;
use ibis_core::contract::{EngineError, ErrorCode};
use ibis_core::destination::System;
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
    IndexStatus,
}

#[derive(Debug, Clone, Copy)]
pub struct ActionSpec {
    pub id: ActionId,
    pub route: Route,
    pub picker: Option<PickerActionId>,
    pub agent: Option<AgentAccess>,
    pub confirmation: Confirmation,
}

impl ActionSpec {
    pub fn label_id(self) -> Option<&'static str> {
        self.picker.map(keys::label_id)
    }

    pub fn shortcuts(self, system: System) -> &'static [&'static str] {
        self.picker.map_or(&[], |key| keys::defaults(key, system))
    }

    pub fn repeatable(self) -> bool {
        match self.route {
            Route::Public(method) => method.repeatable(),
            Route::Shell(method) => method.turn() == Turn::Read,
        }
    }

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

    pub fn params_schema(self) -> Value {
        match self.route {
            Route::Public(method) => method.params_schema(),
            Route::Shell(method) => method.params_schema(),
        }
    }

    pub fn result_schema(self) -> Value {
        match self.route {
            Route::Public(method) => method.result_schema(),
            Route::Shell(method) => method.result_schema(),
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

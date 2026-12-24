//! How settings name an app, and the outputs a citation can take.
pub mod output;
use ibis_core::destination::{AppId, System};

/// The key settings remember an app under.
pub fn app_key(id: &AppId) -> String {
    let system = match id.system {
        System::Macos => "macos",
        System::Windows => "windows",
        System::Linux => "linux",
        System::Web => "web",
    };
    format!("{system}:{}", id.normalized())
}

//! How settings name an app, and the outputs a citation can take.
use ibis_core::destination::{AppId, System};

/// The key settings remember an app under.
pub fn app_key(id: &AppId) -> String {
    format!("{}:{}", system_name(id.system), id.normalized())
}

pub(crate) const fn system_name(system: System) -> &'static str {
    match system {
        System::Macos => "macos",
        System::Windows => "windows",
        System::Linux => "linux",
        System::Web => "web",
    }
}

//! The Tauri host for native Windows delivery.

use ibis_core::destination::{AppPaste, CopyReason};
use ibis_native::paste::windows::Host;
use tauri::{AppHandle, Manager};

pub(crate) struct TauriHost<'a>(pub &'a AppHandle);

impl Host for TauriHost<'_> {
    fn picker_hwnd(&self) -> Option<usize> {
        Some(self.0.get_webview_window("main")?.hwnd().ok()?.0 as usize)
    }

    fn last_target(&self) -> &ibis_native::paste::LastTarget {
        self.0.state::<super::LastTarget>().inner()
    }

    fn app_choice(&self, captured: &super::Captured) -> Result<Option<AppPaste>, CopyReason> {
        crate::destination::paste_for_capture(&self.0.state(), captured)
    }

    fn generation(&self) -> u64 {
        self.0.state::<crate::picker::PickerGeneration>().current()
    }

    fn warn_key_release(&self) {
        crate::diagnostics::report(Err::<(), ()>(()), crate::diagnostics::NativeIssue::PasteKeyRelease);
    }
}

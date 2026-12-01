use tauri::AppHandle;
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons};

pub(crate) fn announce(app: &AppHandle) {
    if app.config().identifier != "com.ibiscite.ibis.nightly" || crate::login_item::launched_as_macos_login_item() {
        return;
    }
    crate::panel::activate_for_dialog(app);
    let handle = app.clone();
    app.dialog()
        .message("Ibis Nightly is now a native Mac app for macOS 15 and later. Download the native app to keep getting Nightly updates.")
        .title("Ibis Nightly has moved")
        .buttons(MessageDialogButtons::OkCancelCustom("Get Ibis Nightly".into(), "Later".into()))
        .show(move |get_nightly| {
            if get_nightly {
                crate::feedback::open_in_browser(&handle, "https://ibiscite.org/get/#mac-nightly".into());
            }
        });
}

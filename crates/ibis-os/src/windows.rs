//! How many windows an app has open. No title, content or picture is read.

/// LibreOffice's windows, dialogs not counted. `None` where the
/// system gives no such list, or where none is in it.
#[cfg(windows)]
#[allow(unsafe_code)]
pub fn libreoffice() -> Option<usize> {
    use windows_sys::Win32::Foundation::{HWND, LPARAM};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GW_OWNER, GetClassNameW, GetWindow, IsWindowVisible,
    };
    use windows_sys::core::BOOL;

    unsafe extern "system" fn count(window: HWND, total: LPARAM) -> BOOL {
        let mut class = [0; 16];
        // SAFETY: the buffer has the length given, and a window that is gone only answers with 0.
        let (length, shown) = unsafe {
            let length = GetClassNameW(window, class.as_mut_ptr(), 16);
            (
                length,
                IsWindowVisible(window) != 0 && GetWindow(window, GW_OWNER).is_null(),
            )
        };
        let class = &class[..usize::try_from(length).unwrap_or(0)];
        if shown && class.iter().copied().eq("SALFRAME".encode_utf16()) {
            // SAFETY: `total` is the counter below, which outlives the call and is used nowhere else meanwhile.
            unsafe { *(total as *mut usize) += 1 };
        }
        1
    }

    let mut total = 0_usize;
    // SAFETY: `count` is called only during this call, on this thread, with the pointer to `total`.
    let listed = unsafe { EnumWindows(Some(count), &raw mut total as LPARAM) };
    (listed != 0 && total > 0).then_some(total)
}

/// Its windows on the screen, by the name of the app they belong to, which
/// needs no permission.
#[cfg(target_os = "macos")]
pub fn libreoffice() -> Option<usize> {
    on_screen(|app| app.starts_with("LibreOffice") || app == "soffice")
}

#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
fn on_screen(app: impl Fn(&str) -> bool) -> Option<usize> {
    use objc2_core_foundation::{CFArray, CFDictionary, CFNumber, CFString, CFType};
    use objc2_core_graphics::{CGWindowListCopyWindowInfo, CGWindowListOption, kCGWindowLayer, kCGWindowOwnerName};

    let listed = CGWindowListOption::OptionOnScreenOnly | CGWindowListOption::ExcludeDesktopElements;
    let windows = CGWindowListCopyWindowInfo(listed, 0)?;
    // SAFETY: the system documents an array of dictionaries whose keys are strings; each value's type is checked below.
    let windows: &CFArray<CFDictionary<CFString, CFType>> = unsafe { windows.cast_unchecked() };
    // SAFETY: both keys are constants of the system.
    let (owner, layer) = unsafe { (kCGWindowOwnerName, kCGWindowLayer) };
    let total = windows
        .iter()
        .filter(|window| {
            let owner = window.get(owner).and_then(|name| name.downcast::<CFString>().ok());
            let layer = window.get(layer).and_then(|layer| layer.downcast::<CFNumber>().ok());
            owner.is_some_and(|name| app(&name.to_string())) && layer.and_then(|layer| layer.as_i64()) == Some(0)
        })
        .count();
    (total > 0).then_some(total)
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn libreoffice() -> Option<usize> {
    None
}

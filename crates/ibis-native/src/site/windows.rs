//! The Windows read checks the retained window's process and follows UI
//! Automation control types, classes, IDs and visibility to the active tab's
//! Document. It reads only that Document's own URL through its Value pattern.
//! It never reads focus, names, text or any Document's children. Of an editor it reads the
//! window's title, which Windows keeps itself, so a busy editor can't hold it up.

use std::cell::Cell;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::time::Instant;

use ibis_core::destination::{AppId, System};
use uiautomation::patterns::UIValuePattern;
use uiautomation::types::{ControlType, TreeScope, UIProperty};
use uiautomation::{UIAutomation, UIElement};
use winsafe::{self as w, co};

/// Controls the walk may look at before giving up: a browser window's own
/// controls are a few dozen; a page is never entered.
const MAX_ELEMENTS: usize = 200;

/// Reads still running after their opening gave up on them. A browser that
/// hangs UI Automation costs at most this many threads, never one per opening.
static PENDING: AtomicUsize = AtomicUsize::new(0);
const MAX_PENDING: usize = 2;

/// Counts a running read until its thread ends.
struct Pending;

impl Pending {
    fn start() -> Option<Self> {
        if PENDING.fetch_add(1, Ordering::AcqRel) >= MAX_PENDING {
            PENDING.fetch_sub(1, Ordering::AcqRel);
            return None;
        }
        Some(Self)
    }
}

impl Drop for Pending {
    fn drop(&mut self) {
        PENDING.fetch_sub(1, Ordering::AcqRel);
    }
}

pub(super) struct Native;

impl super::Source for Native {
    fn front(&self) -> Option<(i32, AppId)> {
        let window = w::HWND::GetForegroundWindow()?;
        let (_, pid) = window.GetWindowThreadProcessId();
        let process = w::HPROCESS::OpenProcess(co::PROCESS::QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let path = process.QueryFullProcessImageName(co::PROCESS_NAME::WIN32).ok()?;
        let id = path.rsplit(['\\', '/']).next()?.to_owned();
        Some((
            i32::try_from(pid).ok()?,
            AppId {
                system: System::Windows,
                id,
            },
        ))
    }

    fn allowed(&self) -> bool {
        true
    }

    fn address(&self, captured: super::CapturedWindow, pid: i32, deadline: Instant) -> Option<String> {
        let super::CapturedWindow::Windows(handle) = captured else {
            return None;
        };
        read_address(handle, u32::try_from(pid).ok()?, deadline)
    }

    fn title(&self, captured: super::CapturedWindow, pid: i32, _: Instant) -> Option<String> {
        let super::CapturedWindow::Windows(handle) = captured else {
            return None;
        };
        // The capture was this moment. With another window in front by now there is no title.
        let window = w::HWND::GetForegroundWindow().filter(|front| front.ptr() as usize == handle)?;
        (window.GetWindowThreadProcessId().1 == u32::try_from(pid).ok()?)
            .then(|| window.GetWindowText().ok())
            .flatten()
    }
}

/// The address read needs COM on its own thread. Keep all
/// UIA calls under the same worker limit and the caller's deadline; a late
/// answer is dropped with the channel.
fn read_address(handle: usize, pid: u32, deadline: Instant) -> Option<String> {
    if Instant::now() >= deadline {
        return None;
    }
    let pending = Pending::start()?;
    let (send, receive) = mpsc::sync_channel(1);
    std::thread::Builder::new()
        .name("ibis-site".into())
        .spawn(move || {
            let _pending = pending;
            let result = (|| {
                if Instant::now() >= deadline {
                    return None;
                }
                let automation = UIAutomation::new().ok()?;
                let handle = windows::Win32::Foundation::HWND(handle as *mut std::ffi::c_void);
                let window = automation
                    .element_from_handle(uiautomation::types::Handle::from(handle))
                    .ok()?;
                if window.get_process_id().ok()? != pid {
                    return None;
                }
                let document = active_document(&automation, &window, deadline)?;
                if Instant::now() >= deadline || document.is_offscreen().ok()? {
                    return None;
                }
                // Chromium's Value pattern gets the URL from the document tree.
                let url = document.get_pattern::<UIValuePattern>().ok()?.get_value().ok()?;
                // A browser-owned document can be exposed before the tab's
                // page. Only web addresses can select a site format.
                (url.starts_with("https://") || url.starts_with("http://")).then_some(url)
            })();
            let _ = send.send(result);
        })
        .ok()?;
    receive
        .recv_timeout(deadline.saturating_duration_since(Instant::now()))
        .ok()
        .flatten()
}

/// Follow Chromium's window frame to the visible tab contents. The sidebar,
/// toolbar and owned popups are outside this branch.
fn active_document(automation: &UIAutomation, window: &UIElement, deadline: Instant) -> Option<UIElement> {
    let element = automation.create_cache_request().ok()?;
    element.set_tree_scope(TreeScope::Element).ok()?;
    let next_level = automation.create_cache_request().ok()?;
    next_level.set_tree_scope(TreeScope::Children).ok()?;
    let raw_view = automation.create_true_condition().ok()?;
    next_level.set_tree_filter(raw_view.clone()).ok()?;
    for property in [UIProperty::ClassName, UIProperty::ControlType, UIProperty::IsOffscreen] {
        element.add_property(property).ok()?;
        next_level.add_property(property).ok()?;
    }
    element.add_property(UIProperty::AutomationId).ok()?;
    let visible = automation
        .create_property_condition(UIProperty::IsOffscreen, false.into(), None)
        .ok()?;
    let pane_kind = automation
        .create_property_condition(UIProperty::ControlType, (ControlType::Pane as i32).into(), None)
        .ok()?;
    let visible_pane = automation.create_and_condition(pane_kind, visible).ok()?;

    let remaining = Cell::new(MAX_ELEMENTS);
    let spend = |count| {
        remaining.set(remaining.get().checked_sub(count)?);
        Some(())
    };
    let search = |parent: &UIElement, condition, cache| {
        if remaining.get() == 0 || Instant::now() >= deadline {
            return None;
        }
        let matches = parent
            .find_all_build_cache(TreeScope::Children, &condition, cache)
            .ok()?;
        spend(matches.len())?;
        Some(matches)
    };
    let pane = |parent: &UIElement, first: &str, second: Option<&str>, cache| {
        let class = |name: &str| {
            automation
                .create_property_condition(UIProperty::ClassName, name.into(), None)
                .ok()
        };
        let mut condition = class(first)?;
        if let Some(second) = second {
            condition = automation.create_or_condition(condition, class(second)?).ok()?;
        }
        let condition = automation.create_and_condition(condition, visible_pane.clone()).ok()?;
        let mut matches = search(parent, condition, cache)?;
        if matches.len() != 1 {
            return None;
        }
        matches.pop()
    };
    // Prefetch one level under a matching Pane. The cache can include a
    // Document's metadata but cannot reach any of its children.
    let children = |parent: &UIElement| {
        let children = parent.get_cached_children().ok()?;
        spend(children.len())?;
        Some(children)
    };

    let root = pane(window, "BrowserRootView", None, &element)?;
    let non_client = pane(&root, "NonClientView", None, &next_level)?;
    let frame = only_visible_pane(
        children(&non_client)?,
        &["BrowserFrameViewWin", "EdgeBrowserFrameViewWin"],
    )?;
    // Chrome labels ContentsContainerView Chrome_WidgetWin_1 and Edge labels
    // it View.
    let contents_class = if frame.get_cached_classname().ok()? == "EdgeBrowserFrameViewWin" {
        "View"
    } else {
        "Chrome_WidgetWin_1"
    };
    let browser = pane(&frame, "BrowserView", None, &next_level)?;
    let layout_classes = ["MultiContentsView", "SidebarContentsSplitView"];
    let mut layout = only_visible_pane(children(&browser)?, &layout_classes)?;
    while layout.get_cached_classname().ok()? == "SidebarContentsSplitView" {
        layout = pane(&layout, layout_classes[0], Some(layout_classes[1]), &element)?;
    }

    let mut document = None;
    for contents in search(&layout, raw_view.clone(), &element)? {
        if contents.get_cached_control_type().ok()? != ControlType::Pane
            || contents.get_cached_classname().ok()? != contents_class
            || contents.is_cached_offscreen().ok()?
        {
            continue;
        }
        let mut roots = 0;
        let mut page = None;
        for child in search(&contents, raw_view.clone(), &element)? {
            if child.get_cached_control_type().ok()? != ControlType::Document || child.is_cached_offscreen().ok()? {
                continue;
            }
            // Chromium also uses the Document role for native browser controls.
            if child.get_cached_automation_id().ok()? != "RootWebArea" {
                continue;
            }
            if roots == 2 {
                return None;
            }
            roots += 1;
            // ContentsContainerView places docked DevTools before the page.
            page = Some(child);
        }
        // Empty panes are common. Two panes exposing pages may be split tabs,
        // so there is no unique active document here.
        if let Some(page) = page {
            if document.is_some() {
                return None;
            }
            document = Some(page);
        }
    }
    document
}

fn only_visible_pane(children: Vec<UIElement>, classes: &[&str]) -> Option<UIElement> {
    let mut pane = None;
    for child in children {
        if child.get_cached_control_type().ok()? == ControlType::Pane
            && classes.contains(&child.get_cached_classname().ok()?.as_str())
            && !child.is_cached_offscreen().ok()?
        {
            if pane.is_some() {
                return None;
            }
            pane = Some(child);
        }
    }
    pane
}

//! Ibis supplies the data it promised itself on the main thread, so a paste
//! that reads the clipboard on a worker never runs Ibis's own code there.
//! AppKit answers a promise on the thread that asks, and the call that keeps
//! promises early needs the main thread, which the default harness does not
//! give a test.

#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
fn main() -> std::process::ExitCode {
    macos::run()
}

#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
mod macos {
    use objc2::rc::Retained;
    use objc2::runtime::{NSObject, NSObjectProtocol, ProtocolObject};
    use objc2::{AllocAnyThread, DefinedClass, define_class, msg_send};
    use objc2_app_kit::{
        NSPasteboard, NSPasteboardItem, NSPasteboardItemDataProvider, NSPasteboardType, NSPasteboardWriting,
    };
    use objc2_foundation::{MainThreadMarker, NSArray, NSData, NSString, NSThread};
    use std::process::ExitCode;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::thread;

    const LAZY: &str = "org.example.invented-note";

    #[derive(Default)]
    pub(super) struct Asked {
        on_main: AtomicUsize,
        elsewhere: AtomicUsize,
    }

    define_class!(
        /// An invented part of Ibis that supplies its copy only when read.
        #[unsafe(super(NSObject))]
        #[ivars = Asked]
        struct Provider;

        unsafe impl NSObjectProtocol for Provider {}

        unsafe impl NSPasteboardItemDataProvider for Provider {
            #[unsafe(method(pasteboard:item:provideDataForType:))]
            fn provide(&self, _board: Option<&NSPasteboard>, item: &NSPasteboardItem, kind: &NSPasteboardType) {
                let asked = self.ivars();
                let counter = if NSThread::isMainThread_class() {
                    &asked.on_main
                } else {
                    &asked.elsewhere
                };
                counter.fetch_add(1, Ordering::AcqRel);
                item.setData_forType(&NSData::with_bytes(b"invented note"), kind);
            }
        }
    );

    impl Provider {
        fn new() -> Retained<Self> {
            let this = Self::alloc().set_ivars(Asked::default());
            // SAFETY: NSObject's designated initializer, called once on a fresh allocation.
            unsafe { msg_send![super(this), init] }
        }
    }

    pub(super) fn run() -> ExitCode {
        let Some(main) = MainThreadMarker::new() else {
            eprintln!("own_promises must run on the main thread");
            return ExitCode::FAILURE;
        };
        let board = NSPasteboard::pasteboardWithUniqueName();
        let provider = Provider::new();
        board.clearContents();
        let item = NSPasteboardItem::new();
        item.setString_forType(
            &NSString::from_str("invented note"),
            &NSString::from_str("public.utf8-plain-text"),
        );
        let kinds = NSArray::from_retained_slice(&[NSString::from_str(LAZY)]);
        let written = item.setDataProvider_forTypes(ProtocolObject::from_ref(&*provider), &kinds)
            && board.writeObjects(&NSArray::from_retained_slice(&[ProtocolObject::<
                dyn NSPasteboardWriting,
            >::from_retained(item)]));
        let count = board.changeCount();

        ibis_native_ffi::keep_own_promises(main);

        let name = board.name().to_string();
        let read = thread::spawn(move || {
            let board = NSPasteboard::pasteboardWithName(&NSString::from_str(&name));
            let items = board.pasteboardItems().map(|items| items.to_vec()).unwrap_or_default();
            items
                .first()
                .and_then(|item| item.dataForType(&NSString::from_str(LAZY)))
                .map(|data| data.to_vec())
        })
        .join()
        .ok()
        .flatten();
        let asked = provider.ivars();
        let checks = [
            (written, "the invented copy is written"),
            (
                asked.on_main.load(Ordering::Acquire) == 1,
                "Ibis supplies its promise on the main thread",
            ),
            (
                asked.elsewhere.load(Ordering::Acquire) == 0,
                "the reading thread asks Ibis for nothing",
            ),
            (board.changeCount() == count, "keeping promises is not a new copy"),
            (
                read.as_deref() == Some(b"invented note".as_slice()),
                "the reading thread gets the data",
            ),
        ];
        let failed: Vec<_> = checks.iter().filter(|(ok, _)| !ok).map(|(_, what)| *what).collect();
        if failed.is_empty() {
            println!("own_promises: ok");
            ExitCode::SUCCESS
        } else {
            eprintln!("own_promises failed: {}", failed.join("; "));
            ExitCode::FAILURE
        }
    }
}

//! Files dropped on the picker or the Ibis window. The engine says what they are for.
use crate::engine::Process;
use gtk::prelude::*;
use gtk::{gdk, gio, glib};
use ibis_core::contract::system_actions::{
    DropPlace, DroppedFiles, SystemAction, SystemActionRequest, SystemActionResult,
};
use std::io;

/// `place` answers at the drop, or refuses it with `None`. `used` hears the answer
/// with the page it was dropped on.
pub fn accept<Page: 'static>(
    widget: &impl IsA<gtk::Widget>,
    place: impl Fn() -> Option<(DropPlace, Page)> + 'static,
    used: impl Fn(Page, io::Result<DroppedFiles>) + Clone + 'static,
) -> gtk::DropTarget {
    let target = gtk::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY);
    target.connect_drop(move |_, value, _, _| {
        let (Some((place, page)), Ok(files)) = (place(), value.get::<gdk::FileList>()) else {
            return false;
        };
        // All of the drag or none of it: the engine counts what was dropped.
        let Some(paths) = (files.files().into_iter())
            .map(|file| file.path()?.into_os_string().into_string().ok())
            .collect::<Option<Vec<_>>>()
        else {
            return false;
        };
        let used = used.clone();
        glib::spawn_future_local(async move {
            let answer = gio::spawn_blocking(move || ask(place, paths)).await;
            used(page, answer.unwrap_or_else(|_| Err(io::ErrorKind::BrokenPipe.into())));
        });
        true
    });
    widget.add_controller(target.clone());
    target
}

fn ask(place: DropPlace, paths: Vec<String>) -> io::Result<DroppedFiles> {
    let (_session, mut stream) = Process::start()?;
    match stream.request_system_action(&SystemActionRequest {
        action: SystemAction::DropFiles { place, paths },
        file: None,
        language: crate::catalogue::language(),
    })? {
        SystemActionResult::DroppedFiles { dropped } => Ok(dropped),
        _ => Err(io::ErrorKind::InvalidData.into()),
    }
}

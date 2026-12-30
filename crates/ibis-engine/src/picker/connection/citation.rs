//! The citation being built: kept between openings, and waiting for its own library.

use super::*;

impl<'a> Connection<'a> {
    pub(super) fn leave_editor(&mut self) {
        if let Some(request) = self.editor.take() {
            self.editors.cancel(&request.id);
        }
    }
}

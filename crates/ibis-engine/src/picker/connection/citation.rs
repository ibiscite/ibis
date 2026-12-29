//! The citation being built: kept between openings, and waiting for its own library.

use super::*;
use ibis_core::contract::picker::{PickerPickRequest, PickerPickResult};

impl<'a> Connection<'a> {
    pub(super) fn leave_editor(&mut self) {
        if let Some(request) = self.editor.take() {
            self.editors.cancel(&request.id);
        }
    }

    pub(super) fn pick(&mut self, request: &PickerPickRequest) -> PickerPickResult {
        match request {
            PickerPickRequest::Begin { style } => {
                self.asked = None;
                match self.editors.begin_docs(style) {
                    Ok(asked) => {
                        self.asked = Some(asked);
                        PickerPickResult::Waiting {}
                    }
                    Err(crate::cayw::Refusal::Busy) => PickerPickResult::Busy {},
                    Err(_) => PickerPickResult::Closed {},
                }
            }
            PickerPickRequest::Wait {} => {
                let result = self
                    .asked
                    .as_ref()
                    .map_or(PickerPickResult::Ended {}, editors::Asked::wait);
                if result != (PickerPickResult::Waiting {}) {
                    // The picker closes its own request once it has its receipt.
                    self.asked = None;
                }
                result
            }
            PickerPickRequest::Cancel {} => {
                self.asked = None;
                PickerPickResult::Ended {}
            }
        }
    }
}

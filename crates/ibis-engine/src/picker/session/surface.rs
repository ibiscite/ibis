use ibis_core::contract::{
    picker::{PickerEntry, PickerEscapeStep, PickerRow, PickerShelf, PickerStayRule},
    settings::PickerSize,
};

/// Escape steps back and closes. It never discards what a person built; only Start Over does.
const ESCAPE: [PickerEscapeStep; 7] = {
    use PickerEscapeStep::*;
    [Popover, Details, Peek, Palette, Search, Query, Dismiss]
};

const STAY: [PickerStayRule; 5] = {
    use PickerStayRule::*;
    [KeepOpen, ReviewingAddition, ReadingScreen, ChooserOpen, OwnWindowActive]
};

#[derive(Default)]
pub(in crate::picker) struct Surface {
    pub keep_open: bool,
    pub larger: bool,
}

impl super::PickerSession {
    /// Commands has its own highlight. Peek and Reference Actions keep following
    /// the underlying result, or the chosen work on the shelf after Add.
    pub(super) fn reference_target(&self) -> Option<&PickerRow> {
        if self.practice || !self.opening.ready() || self.marks_command() {
            return None;
        }
        if let Some(item) = &self.highlight {
            return self.rows().find(|row| row.is_reference() && &row.id == item);
        }
        let item = self.chosen.as_ref()?;
        self.draft
            .added
            .iter()
            .find(|entry| &entry.row.id == item)
            .map(|entry| &entry.row)
    }
}

impl Surface {
    pub fn shelf(commands: bool, practice: bool, entries: &[PickerEntry]) -> Option<PickerShelf> {
        if commands || practice {
            return None;
        }
        match entries {
            [] => None,
            [entry] => Some(PickerShelf::Edit {
                target: entry.edit_target.clone(),
            }),
            _ => Some(PickerShelf::References {}),
        }
    }

    pub fn project(&self, size: PickerSize) -> (Vec<PickerEscapeStep>, Vec<PickerStayRule>, bool, PickerSize) {
        (
            ESCAPE.into(),
            STAY.into(),
            self.keep_open,
            if self.larger { PickerSize::Large } else { size },
        )
    }

    /// A warm close ends the temporary size. The pin belongs to the connected
    /// picker and changes only when the person uses Keep Open.
    pub fn close(&mut self) {
        self.larger = false;
    }
}

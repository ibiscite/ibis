use ibis_core::contract::{
    picker::{PickerEscapeStep, PickerStayRule},
    settings::PickerSize,
};

const ESCAPE: [PickerEscapeStep; 7] = {
    use PickerEscapeStep::*;
    [Popover, Details, Peek, Palette, Query, Draft, Dismiss]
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

impl Surface {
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

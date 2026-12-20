//! Local integrations. IDs are open, while each setup control has one host action.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceControl {
    ChooseFile,
    OpenExport,
    Zotero { web_label: &'static str },
}

/// The label is a shared Fluent message ID. File capabilities are determined
/// from the observed format at read time, never inferred from the manager.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SourceInfo {
    pub id: &'static str,
    pub label: &'static str,
    pub control: SourceControl,
}

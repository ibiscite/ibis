use super::*;

pub(super) struct Module;

impl Source for Module {
    fn info(&self) -> SourceInfo {
        SourceInfo {
            id: ID,
            label: "settings-manager-endnote",
            control: SourceControl::OpenExport,
        }
    }

    fn live_adapter(&self) -> bool {
        true
    }

    fn find(&self, home: &Path) -> Vec<FoundFile> {
        managers::exports(
            home,
            Vec::new(),
            &["My EndNote Library.xml", "EndNote.xml", "EndNote Library.xml"],
            &["EndNote"],
            "xml",
        )
    }
}

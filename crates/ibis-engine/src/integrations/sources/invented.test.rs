use super::*;

pub(super) struct Module;

impl Source for Module {
    fn info(&self) -> SourceInfo {
        SourceInfo {
            id: ID,
            label: "demo-example",
            control: SourceControl::OpenExport,
        }
    }

    fn find(&self, home: &Path) -> Vec<FoundFile> {
        managers::exports(home, Vec::new(), &["Invented.bib"], &[], "bib")
    }
}

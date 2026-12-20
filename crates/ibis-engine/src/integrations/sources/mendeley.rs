use super::*;

pub(super) struct Module;

impl Source for Module {
    fn info(&self) -> SourceInfo {
        SourceInfo {
            id: ID,
            label: "settings-manager-mendeley",
            control: SourceControl::OpenExport,
        }
    }

    fn find(&self, home: &Path) -> Vec<FoundFile> {
        managers::exports(
            home,
            Vec::new(),
            &["My Collection.bib", "Mendeley.bib", "Mendeley Library.bib"],
            &["Mendeley", "Mendeley Desktop", "Mendeley Reference Manager"],
            "bib",
        )
    }
}

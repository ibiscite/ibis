use super::*;

pub(super) struct Module;

impl Source for Module {
    fn info(&self) -> SourceInfo {
        SourceInfo {
            id: ID,
            label: "settings-manager-jabref",
            control: SourceControl::OpenExport,
        }
    }

    fn find(&self, home: &Path) -> Vec<FoundFile> {
        managers::exports(
            home,
            managers::jabref_files_in(home),
            &["JabRef.bib"],
            &["JabRef"],
            "bib",
        )
    }
}

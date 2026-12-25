//! What rests until after the first release: hidden from people here, once for
//! every app, while its code stays. Bringing a part back is one arm below.
use super::settings::OnlineService;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Resting {
    /// Interface languages no fluent speaker has reviewed.
    DraftLanguages,
    /// Dead links and archived copies of web pages.
    LinkChecks,
    /// Looking a cited case up at CourtListener.
    CaseChecks,
    /// Handing references over through Zenodo or a Gist.
    Uploads,
    /// Showing the demo as a talk.
    Presentation,
    /// Citations in Google Docs that can be updated later. Pasting finished
    /// ones there stays.
    LiveGoogleDocs,
}

impl Resting {
    /// Whether people see it.
    pub const fn offered(self) -> bool {
        match self {
            Self::DraftLanguages
            | Self::LinkChecks
            | Self::CaseChecks
            | Self::Uploads
            | Self::Presentation
            | Self::LiveGoogleDocs => false,
        }
    }

    /// The part that only this service serves.
    pub const fn of(service: OnlineService) -> Option<Self> {
        match service {
            OnlineService::Wayback | OnlineService::Websites => Some(Self::LinkChecks),
            OnlineService::CourtListener => Some(Self::CaseChecks),
            _ => None,
        }
    }
}

#[cfg(test)]
mod broken_on_purpose {
    #[test]
    fn the_summary_names_this_test() {
        assert_eq!(1 + 1, 3, "broken on purpose, to see what GitHub says");
    }
}

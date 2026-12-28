use super::*;

// A configured endpoint never becomes a general-purpose catalogue host.
pub(super) const SOURCE: Catalogue = Catalogue::service(ID, OnlineService::Lab, &[]);

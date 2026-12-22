use super::*;

pub(super) const SOURCE: Catalogue = Catalogue::service(ID, OnlineService::CourtListener, &["www.courtlistener.com"]);

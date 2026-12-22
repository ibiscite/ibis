//! Where the person was in each PDF the picker previews, and how that PDF's
//! printed pages run when it carries no page labels.
//!
//! `pdf-places.json`, beside `settings.json`, holds at most [`MAX_PLACES`]
//! attachments, the most recently read first: an opaque key for each, the PDF
//! page last read and an offset learned from a printed page the person typed.
//! Never a path, title, query or text. It is kept only while Recent citations
//! is on and removed when it is turned off. The last process to write wins.

use ibis_core::contract::picker::{PickerPdfPlace, PickerPdfPlaceRequest};
use ibis_core::contract::preview::PreviewPlace;
use ibis_core::contract::{Fingerprint, ItemRef};
use ibis_os::atomic_file::AtomicFile;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// Attachments remembered; the one read longest ago goes first.
pub const MAX_PLACES: usize = 200;
/// Pages a PDF may have, as the reader reads it.
const MAX_PAGE: u32 = 10_000;
/// Printed numbers above this are not page numbers.
const MAX_PRINTED: u32 = 100_000;
const MAX_BYTES: usize = 64 * 1024;
const VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Place {
    key: Fingerprint,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    page: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    offset: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reader: Option<ReaderPosition>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ReaderPosition {
    revision: Fingerprint,
    place: PreviewPlace,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    version: u32,
    places: Vec<Place>,
}

/// One attachment of one reference, the same across openings and library edits.
pub(crate) fn key(item: &ItemRef, attachment: &str) -> Fingerprint {
    Fingerprint::of_bytes(format!("ibis pdf place\0{}\0{}\0{attachment}", item.library.as_str(), item.key).as_bytes())
}

/// The offset a printed page typed on PDF page `page` (from 1) teaches: only a
/// whole number does. Roman numerals and words leave the offset as it was.
pub(crate) fn learned_offset(page: u32, printed: &str) -> Option<i32> {
    let printed = printed.trim();
    if !(1..=MAX_PAGE).contains(&page) || printed.is_empty() || !printed.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let printed: u32 = printed
        .parse()
        .ok()
        .filter(|printed| (1..=MAX_PRINTED).contains(printed))?;
    i32::try_from(i64::from(printed) - i64::from(page)).ok()
}

/// The places file of one settings profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PdfPlaces {
    path: PathBuf,
}

impl PdfPlaces {
    pub fn beside(settings: &Path) -> Self {
        Self {
            path: settings.with_file_name("pdf-places.json"),
        }
    }

    /// What is remembered for `key`. A PDF with page labels has no offset.
    #[cfg(test)]
    pub(crate) fn place(&self, key: &Fingerprint, labeled: bool) -> PickerPdfPlace {
        let found = self.read().places.into_iter().find(|place| &place.key == key);
        answer(key, found.as_ref(), labeled)
    }

    pub(crate) fn reader_place(
        &self,
        key: &Fingerprint,
        revision: &Fingerprint,
    ) -> Option<(PreviewPlace, Option<i32>)> {
        self.read().places.into_iter().find_map(|saved| {
            let reader = saved.reader?;
            (&saved.key == key && &reader.revision == revision).then_some((reader.place, saved.offset))
        })
    }

    pub(crate) fn remember_reader(
        &self,
        request: &PickerPdfPlaceRequest,
        labeled: bool,
        revision: &Fingerprint,
        place: PreviewPlace,
    ) -> io::Result<PickerPdfPlace> {
        self.save(
            request,
            labeled,
            Some(ReaderPosition {
                revision: revision.clone(),
                place,
            }),
        )
    }

    #[cfg(test)]
    pub(crate) fn remember(&self, request: &PickerPdfPlaceRequest, labeled: bool) -> io::Result<PickerPdfPlace> {
        self.save(request, labeled, None)
    }

    fn save(
        &self,
        request: &PickerPdfPlaceRequest,
        labeled: bool,
        reader: Option<ReaderPosition>,
    ) -> io::Result<PickerPdfPlace> {
        if !(1..=MAX_PAGE).contains(&request.page) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let mut file = self.read();
        let at = file.places.iter().position(|place| {
            place.key == request.key
                && reader.as_ref().is_none_or(|position| {
                    place
                        .reader
                        .as_ref()
                        .is_some_and(|saved| saved.revision == position.revision)
                })
        });
        let mut place = at.map_or_else(
            || Place {
                key: request.key.clone(),
                page: None,
                offset: None,
                reader: None,
            },
            |at| file.places.remove(at),
        );
        if let Some(reader) = reader {
            place.reader = Some(reader);
        }
        place.page = Some(request.page);
        if !labeled
            && let Some(offset) = request
                .printed
                .as_ref()
                .and_then(|printed| learned_offset(printed.page, &printed.label))
        {
            place.offset = Some(offset);
        }
        let reply = answer(&request.key, Some(&place), labeled);
        file.places.insert(0, place);
        file.places.truncate(MAX_PLACES);
        file.version = VERSION;
        let json = serde_json::to_vec(&file)?;
        if let Some(directory) = self.path.parent().filter(|directory| !directory.as_os_str().is_empty()) {
            fs::create_dir_all(directory)?;
        }
        AtomicFile::new(&self.path, &json)?.replace()?;
        Ok(reply)
    }

    /// Remove every place, as when Recent citations is turned off.
    pub fn forget(&self) -> io::Result<()> {
        match fs::remove_file(&self.path) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    }

    /// An unreadable or foreign file remembers nothing; the next save replaces it.
    fn read(&self) -> File {
        crate::settings::read_regular_bytes(&self.path)
            .ok()
            .filter(|bytes| bytes.len() <= MAX_BYTES)
            .and_then(|bytes| serde_json::from_slice::<File>(&bytes).ok())
            .filter(|file| {
                file.version == VERSION
                    && file.places.len() <= MAX_PLACES
                    && file
                        .places
                        .iter()
                        .all(|place| place.page.is_none_or(|page| (1..=MAX_PAGE).contains(&page)))
            })
            .unwrap_or_default()
    }
}

fn answer(key: &Fingerprint, place: Option<&Place>, labeled: bool) -> PickerPdfPlace {
    PickerPdfPlace {
        key: key.clone(),
        page: place.and_then(|place| place.page),
        offset: place.and_then(|place| place.offset).filter(|_| !labeled),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ibis_core::contract::picker::PickerPrintedPage;
    use ibis_core::contract::{ItemRef, LibraryId};

    fn item(key: &str) -> ItemRef {
        ItemRef {
            library: LibraryId::new("invented-library").unwrap(),
            key: key.into(),
        }
    }

    fn typed(page: u32, label: &str) -> Option<PickerPrintedPage> {
        Some(PickerPrintedPage {
            page,
            label: label.into(),
        })
    }

    fn request(key: &Fingerprint, page: u32, printed: Option<PickerPrintedPage>) -> PickerPdfPlaceRequest {
        PickerPdfPlaceRequest {
            key: key.clone(),
            page,
            printed,
        }
    }

    #[test]
    fn reader_position_reopens_only_on_its_saved_revision() {
        let folder = tempfile::tempdir().unwrap();
        let config = folder.path().join("settings.json");
        let chapter = key(&item("invented-chapter"), "ATTACH01");
        let revision = Fingerprint::of_bytes(b"invented edition one");
        let replacement = Fingerprint::of_bytes(b"invented edition two");
        let position = PreviewPlace { page: 5, y: 72_000 };
        PdfPlaces::beside(&config)
            .remember_reader(&request(&chapter, 5, typed(5, "17")), false, &revision, position)
            .unwrap();
        let reopened = PdfPlaces::beside(&config);
        assert_eq!(reopened.reader_place(&chapter, &revision), Some((position, Some(12))));
        assert_eq!(reopened.reader_place(&chapter, &replacement), None);
        let beginning = PreviewPlace { page: 1, y: 0 };
        reopened
            .remember_reader(&request(&chapter, 1, None), false, &replacement, beginning)
            .unwrap();
        assert_eq!(reopened.reader_place(&chapter, &replacement), Some((beginning, None)));
        assert_eq!(reopened.reader_place(&chapter, &revision), Some((position, Some(12))));
        reopened.forget().unwrap();
        assert_eq!(reopened.reader_place(&chapter, &revision), None);
    }

    #[test]
    fn a_typed_page_number_teaches_the_offset_and_a_later_one_updates_it() {
        let folder = tempfile::tempdir().unwrap();
        let places = PdfPlaces::beside(&folder.path().join("settings.json"));
        let chapter = key(&item("invented-chapter"), "ATTACH01");
        assert_eq!(places.place(&chapter, false).offset, None);

        let learned = places
            .remember(&request(&chapter, 1, typed(1, " 215 ")), false)
            .unwrap();
        assert_eq!((learned.page, learned.offset), (Some(1), Some(214)));

        // The fifth PDF page turns out to be printed page 220: the offset follows.
        let updated = places.remember(&request(&chapter, 5, typed(5, "220")), false).unwrap();
        assert_eq!((updated.page, updated.offset), (Some(5), Some(215)));

        // Turning pages keeps it.
        let read = places.remember(&request(&chapter, 9, None), false).unwrap();
        assert_eq!((read.page, read.offset), (Some(9), Some(215)));
    }

    #[test]
    fn roman_numerals_and_words_leave_the_offset_alone() {
        let folder = tempfile::tempdir().unwrap();
        let places = PdfPlaces::beside(&folder.path().join("settings.json"));
        let chapter = key(&item("invented-chapter"), "ATTACH01");
        assert_eq!(
            places
                .remember(&request(&chapter, 2, typed(2, "xii")), false)
                .unwrap()
                .offset,
            None
        );
        places.remember(&request(&chapter, 3, typed(3, "17")), false).unwrap();
        for label in ["xii", "XII", "12a", "1-2", "", "-4", "0", "100001", "١٢"] {
            let kept = places.remember(&request(&chapter, 4, typed(4, label)), false).unwrap();
            assert_eq!(kept.offset, Some(14), "{label:?} must not change the offset");
        }
        assert_eq!(learned_offset(0, "12"), None);
        assert_eq!(learned_offset(30, "1"), Some(-29));
    }

    #[test]
    fn verified_page_labels_win_over_a_typed_number() {
        let folder = tempfile::tempdir().unwrap();
        let places = PdfPlaces::beside(&folder.path().join("settings.json"));
        let labeled = key(&item("invented-labeled"), "ATTACH02");
        let reply = places.remember(&request(&labeled, 3, typed(3, "300")), true).unwrap();
        assert_eq!((reply.page, reply.offset), (Some(3), None));
        assert_eq!(
            places.place(&labeled, false).offset,
            None,
            "a labeled PDF learns nothing"
        );

        // An offset learned before the labels were verified is not offered with them.
        let chapter = key(&item("invented-chapter"), "ATTACH01");
        places.remember(&request(&chapter, 1, typed(1, "215")), false).unwrap();
        assert_eq!(places.place(&chapter, true).offset, None);
        assert_eq!(places.place(&chapter, false).offset, Some(214));
    }

    #[test]
    fn the_last_page_and_offset_outlive_the_session_and_stay_bounded() {
        let folder = tempfile::tempdir().unwrap();
        let settings = folder.path().join("settings.json");
        let bytes = Fingerprint::of_bytes(b"%PDF-invented common bytes");
        let reference = item("invented-chapter");
        let chapter = key(&reference, "ATTACH01");
        let next_attachment = key(&reference, "ATTACH02");
        let other = key(&item("another-chapter"), "ATTACH01");
        let position = PreviewPlace { page: 7, y: 30_000 };
        assert_ne!(chapter, next_attachment, "each attachment has its own place");
        assert_ne!(chapter, other, "shared PDF bytes still have a place per reference");
        PdfPlaces::beside(&settings)
            .remember_reader(&request(&chapter, 7, typed(7, "221")), false, &bytes, position)
            .unwrap();

        let reopened = PdfPlaces::beside(&settings);
        assert_eq!(reopened.reader_place(&chapter, &bytes), Some((position, Some(214))));
        assert_eq!(reopened.reader_place(&next_attachment, &bytes), None);
        assert_eq!(reopened.reader_place(&other, &bytes), None);
        let saved = fs::read_to_string(settings.with_file_name("pdf-places.json")).unwrap();
        assert!(!saved.contains("invented-chapter") && !saved.contains("ATTACH01"));

        let places = PdfPlaces::beside(&settings);
        for index in 0..MAX_PLACES {
            places
                .remember(&request(&key(&item(&format!("invented-{index}")), "A"), 1, None), false)
                .unwrap();
        }
        assert_eq!(places.read().places.len(), MAX_PLACES);
        assert_eq!(
            places.place(&chapter, false).page,
            None,
            "the place read longest ago goes first"
        );

        places.forget().unwrap();
        assert!(!settings.with_file_name("pdf-places.json").exists());
        places.forget().unwrap();
    }

    #[test]
    fn a_damaged_file_remembers_nothing_and_pages_stay_in_range() {
        let folder = tempfile::tempdir().unwrap();
        let settings = folder.path().join("settings.json");
        fs::write(settings.with_file_name("pdf-places.json"), b"{not json").unwrap();
        let places = PdfPlaces::beside(&settings);
        let chapter = key(&item("invented-chapter"), "ATTACH01");
        assert_eq!(places.place(&chapter, false).page, None);
        assert!(places.remember(&request(&chapter, 0, None), false).is_err());
        assert!(places.remember(&request(&chapter, MAX_PAGE + 1, None), false).is_err());
        assert_eq!(
            places.remember(&request(&chapter, 2, None), false).unwrap().page,
            Some(2)
        );
    }
}

use super::fixtures::{TIDE_HITS, paper};
use ibis_sources::pdf::{
    DETAIL_PAGES, MAX_PAGE_TEXT_BYTES, MAX_TEXT_BYTES, checked, checked_details,
    read::extract,
    read_details::{details, invented_pdf_with_details},
    render::{RenderError, Renderer, Reply, Request},
};
use lopdf::{Document, Stream, dictionary};
use std::{
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};

fn pages(renderer: &mut Renderer, count: u32, page_limit: usize) -> Result<Vec<String>, RenderError> {
    let deadline = Instant::now() + Duration::from_secs(15);
    let mut remaining = MAX_TEXT_BYTES;
    (1..=count)
        .map(|page| {
            let Reply::Text(text) = renderer
                .call(Request::Text(page), &|| Instant::now() >= deadline)?
                .reply
            else {
                return Err(RenderError::Damaged);
            };
            let mut text = text.text.replace("\r\n", "\n").replace('ﬁ', "fi");
            if text.len() > page_limit {
                let mut end = page_limit;
                while !text.is_char_boundary(end) {
                    end -= 1;
                }
                text.truncate(end);
            }
            remaining = remaining.checked_sub(text.len()).ok_or(RenderError::ResourceLimit)?;
            Ok(text)
        })
        .collect()
}

fn forms_and_hidden_text() -> Vec<u8> {
    let mut document = Document::load_mem(&paper()).unwrap_or_else(|error| panic!("invented PDF: {error}"));
    let page = document.get_pages()[&5];
    let font = document.add_object(dictionary! {"Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica"});
    let form = document.add_object(Stream::new(
        dictionary! {
            "Type" => "XObject", "Subtype" => "Form", "BBox" => vec![0.into(), 0.into(), 300.into(), 80.into()],
            "Resources" => dictionary! {"Font" => dictionary! {"F" => font}},
        },
        b"BT /F 14 Tf 20 20 Td (Read these form words) Tj ET".to_vec(),
    ));
    let content = document.add_object(Stream::new(
        dictionary! {},
        b"q 1 0 0 1 75 600 cm /Form Do Q BT /F 14 Tf 75 500 Td 3 Tr (Invisible text layer) Tj ET".to_vec(),
    ));
    let page = document
        .get_dictionary_mut(page)
        .unwrap_or_else(|error| panic!("invented page: {error}"));
    page.set("Contents", content);
    page.set(
        "Resources",
        dictionary! {"Font" => dictionary! {"F" => font}, "XObject" => dictionary! {"Form" => form}},
    );
    let mut bytes = Vec::new();
    document
        .save_to(&mut bytes)
        .unwrap_or_else(|error| panic!("invented PDF: {error}"));
    bytes
}

#[test]
#[ignore = "requires the pinned PDFium library from an installed package"]
fn pdfium_text_trial_for_indexing_and_details() {
    let installed = std::env::var_os("IBIS_PDFIUM_TRIAL_EXE");
    let program = installed
        .as_deref()
        .map(Path::new)
        .unwrap_or(Path::new(env!("CARGO_BIN_EXE_ibis")));
    let survey = Arc::new(paper());
    let mut original = extract(&survey, false).unwrap();
    let mut renderer = Renderer::open(program, survey, &|| false).unwrap();
    assert_eq!(renderer.pages(), original.pages);
    assert_eq!(
        renderer.call(Request::Text(1), &|| true).err(),
        Some(RenderError::Cancelled)
    );
    original.text = Some(pages(&mut renderer, original.pages, MAX_TEXT_BYTES).unwrap());
    // Keep the existing verified labels. Renderer labels are for display.
    let indexed = checked(original, false).unwrap();
    let indexed = indexed.text.unwrap();
    let hits = indexed.iter().enumerate().flat_map(|(index, text)| {
        text.lines()
            .filter(|line| line.contains("tide"))
            .map(move |line| (index as u32 + 1, line.trim()))
    });
    assert_eq!(hits.collect::<Vec<_>>(), TIDE_HITS);
    assert!(indexed[1].contains("fi") && indexed[1].contains("Figure 1. Coral"));
    assert!(indexed[4].contains("Turning east"));
    drop(renderer);

    let form = Arc::new(forms_and_hidden_text());
    let expected = extract(&form, false).unwrap().text.unwrap();
    let mut renderer = Renderer::open(program, form, &|| false).unwrap();
    let indexed = pages(&mut renderer, 5, MAX_TEXT_BYTES).unwrap();
    for words in ["Read these form words", "Invisible text layer"] {
        assert_eq!(indexed[4].contains(words), expected[4].contains(words), "{words}");
    }
    drop(renderer);

    let manuscript = Arc::new(invented_pdf_with_details(
        &["DOI: 10.5555/ibis.tide", "Invented survey", "DOI: 10.5555/third.leaf"],
        &[("Title", "An invented survey")],
        None,
    ));
    let mut stated = details(&manuscript).unwrap();
    let expected = checked_details(stated.clone()).unwrap();
    assert_eq!(expected.page_doi.as_deref(), Some("10.5555/ibis.tide"));
    let mut renderer = Renderer::open(program, manuscript, &|| false).unwrap();
    assert_eq!(renderer.pages(), stated.pages);
    stated.text = pages(&mut renderer, DETAIL_PAGES as u32, MAX_PAGE_TEXT_BYTES).unwrap();
    let candidate = checked_details(stated).unwrap();
    assert_eq!(candidate.title, expected.title);
    assert_eq!(candidate.page_doi, expected.page_doi);
}

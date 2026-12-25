use super::fixtures::*;
use ibis_sources::pdf::{invented::invented_scan, render::*};
use std::{path::Path, sync::Arc};

fn renderer(bytes: Vec<u8>) -> Result<Renderer, RenderError> {
    Renderer::open(Path::new(env!("CARGO_BIN_EXE_ibis")), Arc::new(bytes), &|| false)
}

fn call(child: &mut Renderer, request: Request) -> Output {
    child.call(request, &|| false).unwrap()
}

fn page(child: &mut Renderer, n: u32) -> PageInfo {
    let Reply::Page(info) = call(child, Request::Page(n)).reply else {
        panic!()
    };
    info
}

fn text(child: &mut Renderer, n: u32) -> PageText {
    let Reply::Text(text) = call(child, Request::Text(n)).reply else {
        panic!()
    };
    text
}

#[test]
fn persistent_document_and_reopened_export() {
    if !ibis_engine::test_support::has_pdfium() {
        assert_eq!(renderer(paper()).err(), Some(RenderError::Unavailable));
        return;
    }
    assert_eq!(renderer(locked()).err(), Some(RenderError::Password));
    let mut child = renderer(paper()).unwrap();
    assert_eq!(child.pages(), 5);
    for (index, label) in LABELS.iter().enumerate() {
        assert_eq!(page(&mut child, index as u32 + 1).label.as_deref(), *label);
    }
    let Reply::Labels(labels) = call(&mut child, Request::Labels).reply else {
        panic!()
    };
    assert_eq!(labels.iter().map(Option::as_deref).collect::<Vec<_>>(), LABELS);
    assert_eq!(child.call(Request::Page(0), &|| false).err(), Some(RenderError::Page));
    let Reply::Outline(entries) = call(&mut child, Request::Outline).reply else {
        panic!()
    };
    assert_eq!(entries.len(), OUTLINE.len());
    for (entry, (title, number, y)) in entries.iter().zip(OUTLINE) {
        assert_eq!(
            (entry.title.as_str(), entry.level, entry.place),
            (
                title,
                0,
                PreviewPlace {
                    page: number,
                    y: y * 1000
                }
            )
        );
    }
    let second = text(&mut child, 2);
    assert!(
        second.text.contains("Figure 1. Coral") && second.text.contains("Table 1. Depth"),
        "{second:?}"
    );
    assert!(second.text.contains("שלום"), "{:?}", second.text);
    assert!(
        second.text.contains('ﬁ') || second.text.contains("fi"),
        "{:?}",
        second.text
    );
    assert!(second.runs.len() >= 7);
    assert_eq!(second.chars[0].font_size, 18_000);
    let first = second.chars[0].rect.unwrap();
    assert!(
        (71000..=73000).contains(&first.left) && first.top < 72000 && first.bottom >= 72000,
        "{first:?}"
    );
    let rotated = page(&mut child, 5);
    assert_eq!((rotated.rotation, rotated.width, rotated.height), (90, 760000, 588000));
    let rotated_text = text(&mut child, 5);
    let first = rotated_text.chars[0].rect.unwrap();
    assert!(
        first.left <= 700000 && first.right >= 700000 && first.top.abs_diff(60000) < 2000,
        "{first:?}"
    );
    let Reply::Objects(objects) = call(&mut child, Request::Objects(2)).reply else {
        panic!()
    };
    let figure = objects.iter().find(|o| o.kind == ObjectKind::Image).unwrap().rect;
    assert_eq!(
        [figure.left, figure.top, figure.right, figure.bottom],
        FIGURE.map(|x| x * 1000)
    );
    assert!(
        objects
            .iter()
            .any(|o| o.kind == ObjectKind::Path && o.rect.top == 310000)
    );

    let export = call(&mut child, Request::Export(vec![3, 2]));
    drop(child);
    let mut copy = renderer(export.bytes).unwrap();
    assert_eq!(copy.pages(), 2);
    assert!(text(&mut copy, 1).text.contains("Last tide"));
    assert!(text(&mut copy, 2).text.contains("Coral"));
    drop(copy);
    let mut duplicate = renderer(duplicate()).unwrap();
    for n in 1..=2 {
        assert_eq!(page(&mut duplicate, n).label.as_deref(), Some("17"));
    }
    drop(duplicate);
    assert!(text(&mut renderer(invented_scan()).unwrap(), 1).text.is_empty());
    let mut large = renderer(book()).unwrap();
    assert_eq!(large.pages(), 500);
    assert_eq!(page(&mut large, 1).label, None);
}

#[test]
fn tiles_are_bgra_and_meet_exactly_even_on_a_rotated_crop() {
    if !ibis_engine::test_support::has_pdfium() {
        return;
    }
    let mut child = renderer(paper()).unwrap();
    for n in [2, 5] {
        let info = page(&mut child, n);
        let whole = Tile {
            page: n,
            scale: 1000,
            clip: None,
        };
        let (full, _) = whole.layout(&info).unwrap();
        let bytes = call(&mut child, Request::Tile(whole)).bytes;
        assert_eq!(bytes.len(), full.byte_len().unwrap());
        if n == 2 {
            let red = 4 * (180 * full.width as usize + 100);
            assert_eq!(&bytes[red..red + 4], &[20, 40, 230, 255]);
            assert_eq!(&bytes[..4], &[255; 4]);
        }
        for (x, width) in [(0, 113), (113, full.width - 113)] {
            let tile = PixelRect {
                x,
                y: 41,
                width,
                height: 271,
            };
            let part = call(
                &mut child,
                Request::Tile(Tile {
                    clip: Some(tile),
                    ..whole
                }),
            )
            .bytes;
            for (row, pixels) in part.chunks_exact(width as usize * 4).enumerate() {
                let start = ((row + 41) * full.width as usize + x as usize) * 4;
                assert!(
                    pixels == &bytes[start..start + pixels.len()],
                    "page {n} tile {x} row {row}"
                );
            }
        }
        let large = Tile { scale: 16000, ..whole };
        assert_eq!(
            child.call(Request::Tile(large), &|| false).err(),
            Some(RenderError::ImageTooLarge)
        );
        let small = PixelRect {
            x: 42,
            y: 66,
            width: 12,
            height: 10,
        };
        assert_eq!(
            call(
                &mut child,
                Request::Tile(Tile {
                    clip: Some(small),
                    ..large
                })
            )
            .bytes
            .len(),
            480
        );
    }
}

#[test]
fn the_words_of_pages_are_those_of_their_text() {
    if !ibis_engine::test_support::has_pdfium() {
        return;
    }
    let mut child = renderer(paper()).unwrap();
    let Reply::Words(words) = call(&mut child, Request::Words(2, 5)).reply else {
        panic!()
    };
    for (n, words) in (2..).zip(&words) {
        assert_eq!(words.as_ref(), Some(&text(&mut child, n).text), "page {n}");
    }
    assert_eq!(words.len(), 4);
    for (first, last) in [(3, 2), (0, 1), (5, 6)] {
        assert_eq!(
            child.call(Request::Words(first, last), &|| false).err(),
            Some(RenderError::Page)
        );
    }
}

/// Zotero keeps a highlight in the PDF's own space, which knows no crop and no turned page.
#[test]
fn a_highlight_lands_on_its_words_even_on_a_rotated_crop() {
    if !ibis_engine::test_support::has_pdfium() {
        return;
    }
    let mut child = renderer(paper()).unwrap();
    let outside = [0, 0, 10_000, 10_000];
    for (n, expected) in [
        (2, (72_000, 72_000, 172_000, 92_000)),
        (5, (680_000, 60_000, 700_000, 160_000)),
    ] {
        let marked = vec![[72_000, 700_000, 172_000, 720_000], outside];
        let Reply::Places(places) = call(&mut child, Request::Places(n, marked)).reply else {
            panic!()
        };
        let place = places[0];
        assert_eq!((place.left, place.top, place.right, place.bottom), expected, "page {n}");
        assert_eq!(places.len(), if n == 5 { 1 } else { 2 }, "page {n}");
    }
}

#[test]
fn nested_images_use_page_coordinates_and_respect_decode_limits() {
    use lopdf::{Document, Stream, dictionary};
    if !ibis_engine::test_support::has_pdfium() {
        return;
    }
    let nested = |width| {
        let mut doc = Document::load_mem(&paper()).unwrap();
        let id = doc.get_pages()[&2];
        let page = doc.get_dictionary(id).unwrap();
        let images = page
            .get(b"Resources")
            .unwrap()
            .as_dict()
            .unwrap()
            .get(b"XObject")
            .unwrap();
        let image = images.as_dict().unwrap().get(b"Red").unwrap().as_reference().unwrap();
        doc.get_object_mut(image)
            .unwrap()
            .as_stream_mut()
            .unwrap()
            .dict
            .set("Width", width);
        let form = doc.add_object(Stream::new(
            dictionary! {
                "Type" => "XObject", "Subtype" => "Form",
                "BBox" => vec![0.into(), 0.into(), 200.into(), 200.into()],
                "Resources" => dictionary!{"XObject"=>dictionary!{"Red"=>image}},
            },
            b"q 160 0 0 80 0 0 cm /Red Do Q".to_vec(),
        ));
        let contents = doc.add_object(Stream::new(dictionary! {}, b"q 1 0 0 1 72 570 cm /Panel Do Q".to_vec()));
        let page = doc.get_dictionary_mut(id).unwrap();
        page.set("Resources", dictionary! {"XObject"=>dictionary!{"Panel"=>form}});
        page.set("Contents", contents);
        let mut bytes = vec![];
        doc.save_to(&mut bytes).unwrap();
        bytes
    };
    let mut good = renderer(nested(1)).unwrap();
    let Reply::Objects(objects) = call(&mut good, Request::Objects(2)).reply else {
        panic!()
    };
    let rect = objects[0].rect;
    assert_eq!([rect.left, rect.top, rect.right, rect.bottom], FIGURE.map(|x| x * 1000));
    drop(good);
    let mut too_large = renderer(nested(70000)).unwrap();
    let tile = Tile {
        page: 2,
        scale: 1000,
        clip: None,
    };
    assert_eq!(
        too_large.call(Request::Tile(tile), &|| false).err(),
        Some(RenderError::ImageTooLarge)
    );
}

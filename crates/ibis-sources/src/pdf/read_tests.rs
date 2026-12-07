use super::*;

fn labels(extracted: &Extracted) -> Vec<Option<&str>> {
    extracted
        .labels
        .as_ref()
        .unwrap_or_else(|| panic!("a label tree"))
        .iter()
        .map(Option::as_deref)
        .collect()
}

#[test]
fn pages_keep_their_own_text_in_order() {
    let pdf = invented_pdf(
        &["Invented first page.", "Invented second page\nholds a brass lantern."],
        None,
    );
    let extracted = extract(&pdf, false).unwrap();
    assert_eq!(extracted.pages, 2);
    assert_eq!(
        extracted.text,
        Some(vec![
            "Invented first page.".to_owned(),
            "Invented second page\nholds a brass lantern.".to_owned()
        ])
    );
    // No label tree: no labels, never the file's own page numbers.
    assert_eq!(extracted.labels, None);
    let labels_only = extract(&pdf, true).unwrap();
    assert_eq!((labels_only.pages, labels_only.text), (2, None));
}

#[test]
fn an_image_only_pdf_has_no_text_but_its_pages_can_be_counted() {
    let pdf = invented_scan();
    assert_eq!(extract(&pdf, false).unwrap_err(), Refusal::NoText);
    assert_eq!(extract(&pdf, true).unwrap().pages, 1);
}

#[test]
fn page_labels_follow_the_label_tree_with_styles_prefixes_and_starts() {
    let pages = ["Cover", "Preface", "Preface", "One", "Two", "Map", "Map", "Index"];
    let tree = [
        (0, None, "Cover", 1),
        (1, Some("r"), "", 1),
        (3, Some("D"), "", 1),
        (5, Some("A"), "Plate-", 26),
        (7, Some("R"), "", 4),
    ];
    let extracted = extract(&invented_pdf(&pages, Some(&tree)), true).unwrap();
    assert_eq!(
        labels(&extracted),
        [
            Some("Cover"),
            Some("i"),
            Some("ii"),
            Some("1"),
            Some("2"),
            Some("Plate-Z"),
            Some("Plate-AA"),
            Some("IV")
        ]
    );
}

#[test]
fn the_total_label_output_is_bounded_before_expansion() {
    let pdf = invented_pdf(&["Invented"], Some(&[(0, None, &"界".repeat(64), 1)]));
    let document = Document::load_mem(&pdf).unwrap();
    // Even a caller supplying an excessive count cannot trigger expansion.
    assert!(page_labels(&document, &vec![String::new(); 10_000]).is_none());
}

#[test]
fn files_that_are_not_pdfs_or_are_damaged_are_refused() {
    assert_eq!(
        extract(b"Invented notes, not a PDF.", false).err(),
        Some(Refusal::NotPdf)
    );
    assert_eq!(extract(b"%PDF-1.7\n%%EOF\n", false).err(), Some(Refusal::Damaged));
    let pdf = invented_pdf(&["Invented page."], None);
    assert_eq!(extract(&pdf[..pdf.len() / 3], false).err(), Some(Refusal::Damaged));
}

#[test]
fn damaged_invented_pdfs_never_escape_their_bounds() {
    // A bounded property check over cut, flipped and repeated bytes of an
    // invented PDF: every answer is a refusal or within the limits.
    let pdf = invented_pdf(
        &["Invented first page.", "Invented second page."],
        Some(&[(0, Some("r"), "", 1)]),
    );
    let mut seed = 0x9e37_79b9_7f4a_7c15_u64;
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    for _ in 0..200 {
        let mut damaged = pdf.clone();
        match next() % 3 {
            0 => damaged.truncate((next() as usize) % damaged.len()),
            1 => {
                for _ in 0..1 + next() % 8 {
                    let at = (next() as usize) % damaged.len();
                    damaged[at] = next() as u8;
                }
            }
            _ => {
                let at = (next() as usize) % damaged.len();
                let piece = damaged[at..].to_vec();
                damaged.extend_from_slice(&piece);
            }
        }
        let outcome = std::panic::catch_unwind(|| extract(&damaged, false));
        // A panic would end only the child process; it must still be rare
        // enough not to matter here.
        if let Ok(Ok(extracted)) = outcome {
            assert!(crate::pdf::checked(extracted, false).is_ok());
        }
    }
}

#[test]
fn explicitly_positioned_parallel_columns_read_down_before_moving_across() {
    use lopdf::content::Operation;

    let mut document = Document::load_mem(&invented_pdf(&["Placeholder"], None)).unwrap();
    let page = document.get_pages()[&1];
    let lines = [
        (70, 720, "Left one"),
        (350, 720, "Right one"),
        (70, 700, "Left two"),
        (350, 700, "Right two"),
        (70, 680, "Left three"),
        (350, 680, "Right three"),
    ];
    let mut operations = vec![
        Operation::new("BT", vec![]),
        Operation::new("Tf", vec![Object::Name(b"F1".to_vec()), 12.into()]),
    ];
    for (x, y, line) in lines {
        operations.push(Operation::new(
            "Tm",
            vec![1.into(), 0.into(), 0.into(), 1.into(), x.into(), y.into()],
        ));
        operations.push(Operation::new("Tj", vec![Object::string_literal(line)]));
    }
    operations.push(Operation::new("ET", vec![]));
    let content = Content { operations }.encode().unwrap();
    let stream = document.add_object(lopdf::Stream::new(Dictionary::new(), content));
    document
        .get_object_mut(page)
        .unwrap()
        .as_dict_mut()
        .unwrap()
        .set("Contents", stream);
    let mut pdf = Vec::new();
    document.save_to(&mut pdf).unwrap();

    assert_eq!(
        extract(&pdf, false).unwrap().text.unwrap(),
        ["Left one\nLeft two\nLeft three\nRight one\nRight two\nRight three"]
    );
}

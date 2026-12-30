//! Invented PDFs for tests. Never a real document.

use lopdf::content::{Content, Operation};
use lopdf::{Dictionary, Document, Object};

/// One range of an invented PDF's label tree: its first page from 0, its
/// style (`D`, `R`, `r`, `A`, `a` or none), prefix and first number.
pub type InventedLabels<'a> = (i64, Option<&'a str>, &'a str, i64);

/// An invented PDF for tests and fuzz seeds: one page per text, in Helvetica,
/// with a `/PageLabels` tree when `labels` gives one. Never a real document.
pub fn invented_pdf(pages: &[&str], labels: Option<&[InventedLabels<'_>]>) -> Vec<u8> {
    let name = |name: &str| Object::Name(name.as_bytes().to_vec());
    let mut document = Document::with_version("1.7");
    let tree = document.new_object_id();
    let mut font = Dictionary::new();
    font.set("Type", name("Font"));
    font.set("Subtype", name("Type1"));
    font.set("BaseFont", name("Helvetica"));
    font.set("Encoding", name("WinAnsiEncoding"));
    let font = document.add_object(font);
    let mut fonts = Dictionary::new();
    fonts.set("F1", font);
    let mut resources = Dictionary::new();
    resources.set("Font", fonts);
    let resources = document.add_object(resources);
    let mut kids = Vec::new();
    for text in pages {
        let mut operations = vec![
            Operation::new("BT", vec![]),
            Operation::new("Tf", vec![name("F1"), 12.into()]),
            Operation::new("Td", vec![72.into(), 720.into()]),
        ];
        for (index, line) in text.lines().enumerate() {
            if index > 0 {
                operations.push(Operation::new("Td", vec![0.into(), (-14).into()]));
            }
            operations.push(Operation::new(
                "Tj",
                vec![Object::string_literal(
                    encoding_rs::WINDOWS_1252.encode(line).0.into_owned(),
                )],
            ));
        }
        operations.push(Operation::new("ET", vec![]));
        let content = Content { operations }.encode().unwrap_or_default();
        let content = document.add_object(lopdf::Stream::new(Dictionary::new(), content));
        let mut page = Dictionary::new();
        page.set("Type", name("Page"));
        page.set("Parent", tree);
        page.set("Contents", content);
        page.set("Resources", resources);
        page.set("MediaBox", vec![0.into(), 0.into(), 612.into(), 792.into()]);
        kids.push(Object::Reference(document.add_object(page)));
    }
    let mut root = Dictionary::new();
    root.set("Type", name("Pages"));
    root.set("Count", i64::try_from(kids.len()).unwrap_or_default());
    root.set("Kids", kids);
    document.objects.insert(tree, Object::Dictionary(root));
    let mut catalog = Dictionary::new();
    catalog.set("Type", name("Catalog"));
    catalog.set("Pages", tree);
    if let Some(labels) = labels {
        let mut numbers = Vec::new();
        for (first, style, prefix, start) in labels {
            let mut entry = Dictionary::new();
            if let Some(style) = style {
                entry.set("S", name(style));
            }
            if !prefix.is_empty() {
                entry.set("P", lopdf::text_string(prefix));
            }
            entry.set("St", *start);
            numbers.push(Object::Integer(*first));
            numbers.push(Object::Dictionary(entry));
        }
        let mut tree = Dictionary::new();
        tree.set("Nums", numbers);
        catalog.set("PageLabels", tree);
    }
    let catalog = document.add_object(catalog);
    document.trailer.set("Root", catalog);
    let mut bytes = Vec::new();
    let _ = document.save_to(&mut bytes);
    bytes
}

/// An invented PDF for tests and fuzz seeds: [`invented_pdf`]'s pages with an
/// Info dictionary of `info` text strings and, when given, `xmp` as its
/// metadata stream. Never a real document.
///
/// [`invented_pdf`]: invented_pdf
pub fn invented_pdf_with_details(pages: &[&str], info: &[(&str, &str)], xmp: Option<&str>) -> Vec<u8> {
    let bytes = invented_pdf(pages, None);
    let Ok(mut document) = Document::load_mem(&bytes) else {
        return bytes;
    };
    if !info.is_empty() {
        let mut dictionary = Dictionary::new();
        for (key, value) in info {
            dictionary.set(key.as_bytes().to_vec(), lopdf::text_string(value));
        }
        let id = document.add_object(dictionary);
        document.trailer.set("Info", id);
    }
    if let Some(xmp) = xmp {
        let mut dictionary = Dictionary::new();
        dictionary.set("Type", Object::Name(b"Metadata".to_vec()));
        dictionary.set("Subtype", Object::Name(b"XML".to_vec()));
        let id = document.add_object(lopdf::Stream::new(dictionary, xmp.as_bytes().to_vec()));
        if let Ok(catalog) = document.catalog_mut() {
            catalog.set("Metadata", id);
        }
    }
    let mut bytes = Vec::new();
    let _ = document.save_to(&mut bytes);
    bytes
}

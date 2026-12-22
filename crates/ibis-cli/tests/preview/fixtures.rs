//! Invented examples shared by the reader, renderer and preview session tests.
use ibis_sources::pdf::read::invented_pdf;
use lopdf::{Document, EncryptionState, EncryptionVersion, Object, Permissions, Stream, dictionary};
use std::path::Path;

pub const LABELS: [Option<&str>; 5] = [Some("i"), Some("17"), Some("18"), None, Some("A-3")];
pub const TIDE_HITS: [(u32, &str); 4] = [
    (1, "A tide survey"),
    (2, "Left tide"),
    (2, "Right tide"),
    (3, "Last tide"),
];
// Top left and bottom right in displayed page points.
pub const FIGURE: [i32; 4] = [72, 142, 232, 222];
pub const OUTLINE: [(&str, u32, i32); 2] = [("Survey", 2, 72), ("Readings", 3, 92)];

fn save(mut doc: Document) -> Vec<u8> {
    let mut bytes = Vec::new();
    doc.save_to(&mut bytes).unwrap();
    bytes
}

pub fn paper() -> Vec<u8> {
    let bytes = invented_pdf(
        &["A tide survey", "", "Last tide", "Unnumbered leaf", "Turning east"],
        Some(&[
            (0, Some("r"), "", 1),
            (1, Some("D"), "", 17),
            (3, None, "", 1),
            (4, Some("D"), "A-", 3),
        ]),
    );
    let mut doc = Document::load_mem(&bytes).unwrap();
    let pages = doc.get_pages();
    let outline = doc.new_object_id();
    let first = doc.new_object_id();
    let last = doc.new_object_id();
    let entry = |(title, page, y): (&str, u32, i32)| {
        dictionary! {
            "Title" => Object::string_literal(title), "Parent" => outline,
            "Dest" => vec![pages[&page].into(), "XYZ".into(), 0.into(), (792i32-y).into(), 0.into()],
        }
    };
    let mut survey = entry(OUTLINE[0]);
    survey.set("Next", last);
    let mut readings = entry(OUTLINE[1]);
    readings.set("Prev", first);
    doc.set_object(first, survey);
    doc.set_object(last, readings);
    doc.set_object(
        outline,
        dictionary! {"Type"=>"Outlines", "First"=>first, "Last"=>last, "Count"=>2},
    );
    doc.catalog_mut().unwrap().set("Outlines", outline);

    let image = doc.add_object(Stream::new(
        dictionary! {
            "Type"=>"XObject", "Subtype"=>"Image", "Width"=>1, "Height"=>1,
            "ColorSpace"=>"DeviceRGB", "BitsPerComponent"=>8,
        },
        vec![230, 40, 20],
    ));
    // Custom encoding with an explicit Unicode map, including a single fi
    // ligature and the Hebrew letters of shalom in visual order.
    let cmap = doc.add_object(Stream::new(
        dictionary! {},
        br#"/CIDInit /ProcSet findresource begin
12 dict begin begincmap
/CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def
/CMapName /Invented def /CMapType 2 def
1 begincodespacerange
<00> <FF>
endcodespacerange
5 beginbfchar
<01> <FB01>
<02> <05DD>
<03> <05D5>
<04> <05DC>
<05> <05E9>
endbfchar
endcmap CMapName currentdict /CMap defineresource pop end end"#
            .to_vec(),
    ));
    let unicode = doc.add_object(dictionary!{
        "Type"=>"Font", "Subtype"=>"Type1", "BaseFont"=>"Helvetica", "ToUnicode"=>cmap,
        "Encoding"=>dictionary!{"BaseEncoding"=>"WinAnsiEncoding",
            "Differences"=>vec![1.into(),"fi".into(),"afii57677".into(),"afii57669".into(),"afii57676".into(),"afii57689".into()]},
    });
    let font = doc.add_object(dictionary! {"Type"=>"Font","Subtype"=>"Type1","BaseFont"=>"Helvetica"});
    let [left, top, right, bottom] = FIGURE;
    let (w, h, y) = (right - left, bottom - top, 792 - bottom);
    let content = doc.add_object(Stream::new(
        dictionary! {},
        format!(
            r#"BT /F 18 Tf 72 720 Td (Survey) Tj ET
BT /F 12 Tf 72 700 Td (See Figure 1 below.) Tj ET
BT /F 12 Tf 72 680 Td (Left tide) Tj ET
BT /F 12 Tf 322 680 Td (Right tide) Tj ET
q {w} 0 0 {h} {left} {y} cm /Red Do Q
BT /F 12 Tf 72 550 Td (Figure 1. Coral) Tj ET
BT /F 12 Tf 72 490 Td (Table 1. Depth) Tj ET
0 0 1 rg 72 480 160 2 re f 0 0 0 rg
BT /F 12 Tf 72 460 Td (East) Tj 100 0 Td (Six) Tj ET
BT /F 12 Tf 72 440 Td (West) Tj 100 0 Td (Ten) Tj ET
BT /U 14 Tf 72 400 Td <01> Tj ET
BT /U 14 Tf 72 360 Td <02030405> Tj ET"#
        )
        .into_bytes(),
    ));
    let page = doc.get_dictionary_mut(pages[&2]).unwrap();
    page.set("Contents", content);
    page.set(
        "Resources",
        dictionary! {"Font"=>dictionary!{"F"=>font,"U"=>unicode},"XObject"=>dictionary!{"Red"=>image}},
    );
    let page = doc.get_dictionary_mut(pages[&5]).unwrap();
    page.set("Rotate", 90);
    page.set("CropBox", vec![12.into(), 20.into(), 600.into(), 780.into()]);
    save(doc)
}

pub fn duplicate() -> Vec<u8> {
    invented_pdf(
        &["First leaf", "Second leaf"],
        Some(&[(0, Some("D"), "", 17), (1, Some("D"), "", 17)]),
    )
}

pub fn parity_paper() -> Vec<u8> {
    let mut doc = Document::load_mem(&paper()).unwrap();
    let pages = doc.get_pages();
    let font = doc.add_object(dictionary! {"Type"=>"Font", "Subtype"=>"Type1", "BaseFont"=>"Helvetica"});
    let cover = doc.add_object(Stream::new(
        dictionary! {},
        b"BT /F 12 Tf 72 720 Td (A tide survey) Tj 0 -30 Td (doi:10.5555/invented.tides) Tj ET".to_vec(),
    ));
    let page = doc.get_dictionary_mut(pages[&1]).unwrap();
    page.set("Contents", cover);
    page.set("Resources", dictionary! {"Font"=>dictionary!{"F"=>font}});
    let form = doc.add_object(Stream::new(
        dictionary! {
            "Type"=>"XObject", "Subtype"=>"Form",
            "BBox"=>vec![0.into(), 0.into(), 200.into(), 50.into()],
            "Resources"=>dictionary!{"Font"=>dictionary!{"F"=>font}},
        },
        b"BT /F 12 Tf 10 20 Td (Form sounding) Tj ET".to_vec(),
    ));
    let content = doc.add_object(Stream::new(
        dictionary! {},
        br#"BT /F 12 Tf 300 700 Td (Right upper) Tj 0 -20 Td (Right lower) Tj ET
BT /F 12 Tf 60 700 Td (Left upper) Tj 0 -20 Td (Left lower) Tj ET
q BT /F 12 Tf 3 Tr 60 630 Td (Hidden sounding) Tj ET Q
q 1 0 0 1 60 560 cm /Panel Do Q"#
            .to_vec(),
    ));
    let page = doc.get_dictionary_mut(pages[&5]).unwrap();
    page.set("Contents", content);
    page.set(
        "Resources",
        dictionary! {
            "Font"=>dictionary!{"F"=>font}, "XObject"=>dictionary!{"Panel"=>form},
        },
    );
    save(doc)
}

pub fn book() -> Vec<u8> {
    invented_pdf(&["A long voyage"; 500], None)
}

pub fn locked() -> Vec<u8> {
    let mut doc = Document::load_mem(&invented_pdf(&["Secret island"], None)).unwrap();
    let id = Object::string_literal("invented-id-1234");
    doc.trailer.set("ID", vec![id.clone(), id]);
    let state = EncryptionState::try_from(EncryptionVersion::V2 {
        document: &doc,
        owner_password: "invented owner",
        user_password: "invented reader",
        key_length: 128,
        permissions: Permissions::PRINTABLE,
    })
    .unwrap();
    doc.encrypt(&state).unwrap();
    save(doc)
}

pub fn library(root: &Path) {
    std::fs::write(root.join("survey.pdf"), paper()).unwrap();
    std::fs::write(root.join("appendix.pdf"), duplicate()).unwrap();
    std::fs::write(root.join("tides.bib"),
        "@article{tides, title={A tide survey}, author={Fin, Mira}, year={2026}, pages={17--18}, file={Survey:survey.pdf:PDF;Appendix:appendix.pdf:PDF}}").unwrap();
}

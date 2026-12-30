//! Invented examples shared by the reader, renderer and preview session tests.
use ibis_sources::pdf::invented::invented_pdf;
use lopdf::{Document, EncryptionState, EncryptionVersion, Object, Permissions, Stream, dictionary};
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

/// Four lines on four pages: upright, on their side because the page is turned, on their side on a page that is not,
/// and drawn on their side on a turned page, so that they stand upright again.
pub const TURNED: [&str; 4] = ["First tide", "Second tide", "Third tide", "Fourth tide"];
pub fn turned() -> Vec<u8> {
    let bytes = invented_pdf(&["one", "two", "three", "four"], None);
    let mut doc = Document::load_mem(&bytes).unwrap();
    let pages = doc.get_pages();
    let font = doc.add_object(dictionary! {"Type"=>"Font", "Subtype"=>"Type1", "BaseFont"=>"Helvetica"});
    for (page, turn, drawn_on_its_side) in [(1, 0, false), (2, 90, false), (3, 0, true), (4, 90, true)] {
        let lines: String = TURNED
            .iter()
            .zip(0..)
            .map(|(line, n)| {
                let away = 100 + 20 * n;
                let place = if drawn_on_its_side {
                    format!("0 1 -1 0 {away} 100")
                } else {
                    format!("1 0 0 1 100 {}", 792 - away)
                };
                format!("BT /F 12 Tf {place} Tm ({line}) Tj ET\n")
            })
            .collect();
        let content = doc.add_object(Stream::new(dictionary! {}, lines.into_bytes()));
        let page = doc.get_dictionary_mut(pages[&page]).unwrap();
        page.set("Contents", content);
        page.set("Resources", dictionary! {"Font"=>dictionary!{"F"=>font}});
        page.set("Rotate", turn);
    }
    save(doc)
}

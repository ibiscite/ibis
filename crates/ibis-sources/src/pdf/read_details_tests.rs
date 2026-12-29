use super::super::invented::invented_pdf_with_details;
use super::*;

#[test]
fn values_and_lists_are_bounded_here_too() {
    let long = "w".repeat(MAX_VALUE_BYTES * 2);
    let creators: String = (0..MAX_LIST + 20)
        .map(|i| format!("<rdf:li>Invented Person {i}</rdf:li>"))
        .collect();
    let xmp = format!(
        "<rdf:Description xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\">\
         <dc:title>{long}</dc:title><dc:creator><rdf:Seq>{creators}</rdf:Seq></dc:creator></rdf:Description>"
    );
    let pdf = invented_pdf_with_details(&["Invented page."], &[("Title", &long)], Some(&xmp));
    let (info, xmp) = stated(&pdf);
    assert!(info.title.unwrap().len() <= MAX_VALUE_BYTES);
    assert!(xmp.title.unwrap().len() <= MAX_VALUE_BYTES);
    assert_eq!(xmp.creators.len(), MAX_LIST);
}

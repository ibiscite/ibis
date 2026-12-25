//! CITATION.cff (Citation File Format 1.2.0) from share-safe references.
//!
//! The first reference is the work the file describes: its title and authors
//! are the file's own and it is the `preferred-citation`. Any further
//! references are listed under `references`. Every string is written as a
//! JSON string, which YAML reads as a double-quoted scalar, so no value can
//! change the file's structure.

use std::fmt::Write;

use serde_json::{Map, Value};

use crate::citable::{CitableFields, ExportName};
use crate::contract::CitationError;

/// Whether `fields` has the title and authors a CITATION.cff reference requires.
pub fn writable(fields: &CitableFields) -> bool {
    !authors(fields).is_empty()
        && fields
            .plain()
            .get("title")
            .and_then(Value::as_str)
            .is_some_and(|title| !title.trim().is_empty())
}

/// The whole file for `references`, the first being the work it describes.
pub fn document(references: &[CitableFields]) -> Result<String, CitationError> {
    let Some((first, rest)) = references.split_first() else {
        return Ok(String::new());
    };
    if !references.iter().all(writable) {
        return Err(CitationError::MissingDetails);
    }
    let mut out = String::new();
    out.push_str("cff-version: 1.2.0\n");
    out.push_str("message: \"If you use this work, please cite it as below.\"\n");
    let csl = first.plain();
    if let Some(kind @ ("software" | "dataset")) = cff_type(csl) {
        let _ = writeln!(out, "type: {kind}");
    }
    required_title(&mut out, "", csl)?;
    people(&mut out, "", "authors", authors(first))?;
    if let Some(doi) = first.doi() {
        scalar(&mut out, "", "doi", Some(&Value::String(doi.identifier().to_owned())));
    }
    scalar(&mut out, "", "url", csl.get("URL"));
    out.push_str("preferred-citation:\n");
    reference(&mut out, "  ", first)?;
    if !rest.is_empty() {
        out.push_str("references:\n");
        for fields in rest {
            reference(&mut out, "  - ", fields)?;
        }
    }
    Ok(out)
}

/// One reference object. `lead` starts its first line; later lines are
/// indented to match.
fn reference(out: &mut String, lead: &str, fields: &CitableFields) -> Result<(), CitationError> {
    let indent = " ".repeat(lead.len());
    let csl = fields.plain();
    let _ = writeln!(out, "{lead}type: {}", cff_type(csl).unwrap_or("generic"));
    required_title(out, &indent, csl)?;
    people(out, &indent, "authors", authors(fields))?;
    if !fields.names("author").is_empty() && !fields.names("editor").is_empty() {
        people(out, &indent, "editors", fields.names("editor"))?;
    }
    let container = if csl.get("type").and_then(Value::as_str) == Some("article-journal") {
        "journal"
    } else {
        "collection-title"
    };
    scalar(out, &indent, container, csl.get("container-title"));
    for (csl_name, cff_name) in [
        ("volume", "volume"),
        ("issue", "issue"),
        ("edition", "edition"),
        ("number", "number"),
        ("ISBN", "isbn"),
        ("ISSN", "issn"),
        ("URL", "url"),
    ] {
        scalar(out, &indent, cff_name, csl.get(csl_name));
    }
    languages(out, &indent, csl.get("language"));
    if let Some(doi) = fields.doi() {
        scalar(out, &indent, "doi", Some(&Value::String(doi.identifier().to_owned())));
    }
    if let Some(page) = csl.get("page").and_then(Value::as_str) {
        match page.split_once(['-', '–', '—']) {
            Some((start, end)) => {
                scalar(out, &indent, "start", Some(&Value::String(start.trim().to_owned())));
                scalar(out, &indent, "end", Some(&Value::String(end.trim().to_owned())));
            }
            None => scalar(out, &indent, "start", Some(&Value::String(page.trim().to_owned()))),
        }
    }
    if let Some(publisher) = csl.get("publisher").and_then(Value::as_str) {
        let _ = writeln!(out, "{indent}publisher:");
        scalar(
            out,
            &format!("{indent}  "),
            "name",
            Some(&Value::String(publisher.to_owned())),
        );
    }
    let year = csl.get("issued").and_then(|date| {
        // An ISO date that was kept as written: `2020-05-04`, `2019/2021`.
        let raw = || date.get("raw")?.as_str()?.split(['-', '/']).next().map(str::to_owned);
        let written = || raw()?.trim().parse().ok();
        crate::summary::issued_year(Some(date)).or_else(written)
    });
    if let Some(year @ 1..=9999) = year {
        let _ = writeln!(out, "{indent}year: {year}");
    }
    if let Some(&[year, month, day]) = date_parts(csl.get("issued")).as_deref() {
        let _ = writeln!(out, "{indent}date-published: \"{year:04}-{month:02}-{day:02}\"");
    }
    if let Some(&[year, month, day]) = date_parts(csl.get("accessed")).as_deref() {
        let _ = writeln!(out, "{indent}date-accessed: \"{year:04}-{month:02}-{day:02}\"");
    }
    Ok(())
}

fn authors(fields: &CitableFields) -> &[ExportName] {
    match fields.names("author") {
        [] => fields.names("editor"),
        authors => authors,
    }
}

fn people(out: &mut String, indent: &str, key: &str, names: &[ExportName]) -> Result<(), CitationError> {
    if names.is_empty() {
        return if key == "authors" {
            Err(CitationError::MissingDetails)
        } else {
            Ok(())
        };
    }
    let _ = writeln!(out, "{indent}{key}:");
    let item = format!("{indent}  - ");
    let rest = format!("{indent}    ");
    for name in names {
        let mut lead = item.as_str();
        let mut entry = |key: &str, value: Option<&str>| {
            if let Some(value) = value.filter(|value| !value.trim().is_empty()) {
                let _ = writeln!(out, "{lead}{key}: {}", quoted(value));
                lead = rest.as_str();
            }
        };
        if let Some(literal) = &name.literal {
            entry("name", Some(literal));
            continue;
        }
        let particles: Vec<_> = [&name.dropping, &name.non_dropping]
            .into_iter()
            .flatten()
            .map(|particle| particle.trim())
            .filter(|particle| !particle.is_empty())
            .collect();
        entry("family-names", name.family.as_deref());
        entry("given-names", name.given.as_deref());
        entry("name-particle", Some(&particles.join(" ")));
        entry("name-suffix", name.suffix.as_deref());
    }
    Ok(())
}

fn required_title(out: &mut String, indent: &str, csl: &Map<String, Value>) -> Result<(), CitationError> {
    let title = scalar_text(csl.get("title")).ok_or(CitationError::MissingDetails)?;
    let _ = writeln!(out, "{indent}title: {}", quoted(&title));
    Ok(())
}

// ISO 639-1 and ISO 639-2 language identifiers, including bibliographic aliases.
// Parsing a BCP 47 tag alone accepts invented codes such as zz.
const ISO_LANGUAGES: &str = "
aa ab ae af ak am an ar as av ay az ba be bg bh bi bm bn bo br bs ca ce ch co cr cs cu cv cy
da de dv dz ee el en eo es et eu fa ff fi fj fo fr fy ga gd gl gn gu gv ha he hi ho hr ht hu hy hz
ia id ie ig ii ik io is it iu ja jv ka kg ki kj kk kl km kn ko kr ks ku kv kw ky la lb lg li ln lo lt lu lv
mg mh mi mk ml mn mr ms mt my na nb nd ne ng nl nn no nr nv ny oc oj om or os pa pi pl ps pt qu
rm rn ro ru rw sa sc sd se sg si sk sl sm sn so sq sr ss st su sv sw ta te tg th ti tk tl tn to tr ts tt tw ty
ug uk ur uz ve vi vo wa wo xh yi yo za zh zu
aar abk ace ach ada ady afa afh afr ain aka akk alb ale alg alt amh ang anp apa ara arc arg arm arn arp art
arw asm ast ath aus ava ave awa aym aze bad bai bak bal bam ban baq bas bat bej bel bem ben ber bho bih
bik bin bis bla bnt bod bos bra bre btk bua bug bul bur byn cad cai car cat cau ceb cel ces cha chb che
chg chi chk chm chn cho chp chr chu chv chy cmc cnr cop cor cos cpe cpf cpp cre crh crp csb cus cym cze
dak dan dar day del den deu dgr din div doi dra dsb dua dum dut dyu dzo efi egy eka ell elx eng enm epo
est eus ewe ewo fan fao fas fat fij fil fin fiu fon fra fre frm fro frr frs fry ful fur gaa gay gba gem
geo ger gez gil gla gle glg glv gmh goh gon gor got grb grc gre grn gsw guj gwi hai hat hau haw heb her
hil him hin hit hmn hmo hrv hsb hun hup hye iba ibo ice ido iii ijo iku ile ilo ina inc ind ine inh ipk
ira iro isl ita jav jbo jpn jpr jrb kaa kab kac kal kam kan kar kas kat kau kaw kaz kbd kha khi khm kho
kik kin kir kmb kok kom kon kor kos kpe krc krl kro kru kua kum kur kut lad lah lam lao lat lav lez lim
lin lit lol loz ltz lua lub lug lui lun luo lus mac mad mag mah mai mak mal man mao map mar mas may mdf
mdr men mga mic min mis mkd mkh mlg mlt mnc mni mno moh mon mos mri msa mul mun mus mwl mwr mya myn myv
nah nai nap nau nav nbl nde ndo nds nep new nia nic niu nld nno nob nog non nor nqo nso nub nwc nya nym
nyn nyo nzi oci oji ori orm osa oss ota oto paa pag pal pam pan pap pau peo per phi phn pli pol pon por
pra pro pus que raj rap rar roa roh rom ron rum run rup rus sad sag sah sai sal sam san sas sat scn sco
sel sem sga sgn shn sid sin sio sit sla slk slo slv sma sme smi smj smn smo sms sna snd snk sog som son
sot spa sqi srd srn srp srr ssa ssw suk sun sus sux swa swe syc syr tah tai tam tat tel tem ter tet tgk
tgl tha tib tig tir tiv tkl tlh tli tmh tog ton tpi tsi tsn tso tuk tum tup tur tut tvl twi tyv udm uga
uig ukr umb urd uzb vai ven vie vol vot wak wal war was wel wen wln wol xal xho yao yap yid yor ypk zap
zbl zen zgh zha zho znd zul zun zza";

fn languages(out: &mut String, indent: &str, value: Option<&Value>) {
    let Some(text) = value.and_then(Value::as_str) else {
        return;
    };
    let mut codes = Vec::new();
    for raw in text.split([',', ';']) {
        let tag = raw.trim().replace('_', "-");
        let Ok(id) = tag.parse::<unic_langid::LanguageIdentifier>() else {
            continue;
        };
        let code = id.language.as_str();
        if ISO_LANGUAGES.split_ascii_whitespace().any(|known| known == code)
            && !codes.iter().any(|seen: &String| seen == code)
        {
            codes.push(code.to_owned());
        }
    }
    if codes.is_empty() {
        return;
    }
    let _ = writeln!(out, "{indent}languages:");
    for code in codes {
        let _ = writeln!(out, "{indent}  - {}", quoted(&code));
    }
}

fn scalar_text(value: Option<&Value>) -> Option<String> {
    let text = match value {
        Some(Value::String(text)) => text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect(),
        Some(Value::Number(number)) => number.to_string(),
        _ => return None,
    };
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

fn scalar(out: &mut String, indent: &str, key: &str, value: Option<&Value>) {
    if let Some(text) = scalar_text(value) {
        let _ = writeln!(out, "{indent}{key}: {}", quoted(&text));
    }
}

fn quoted(text: &str) -> String {
    // Line breaks and other controls become spaces; a JSON string is a YAML
    // double-quoted scalar.
    let text: String = text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    serde_json::to_string(&text).unwrap_or_else(|_| "\"\"".into())
}

fn date_parts(value: Option<&Value>) -> Option<Vec<i64>> {
    let [parts] = value?.get("date-parts")?.as_array()?.as_slice() else {
        return None;
    };
    let parts: Vec<i64> = parts.as_array()?.iter().map(Value::as_i64).collect::<Option<_>>()?;
    let valid = parts.first().is_some_and(|year| (1..=9999).contains(year))
        && parts.get(1).is_none_or(|month| (1..=12).contains(month))
        && parts.get(2).is_none_or(|day| (1..=31).contains(day));
    (valid && !parts.is_empty() && parts.len() <= 3).then_some(parts)
}

fn cff_type(csl: &Map<String, Value>) -> Option<&'static str> {
    Some(match csl.get("type")?.as_str()? {
        "article-journal" => "article",
        "article-magazine" => "magazine-article",
        "article-newspaper" => "newspaper-article",
        "book" => "book",
        "paper-conference" => "conference-paper",
        "dataset" => "dataset",
        "software" => "software",
        "report" => "report",
        "thesis" => "thesis",
        "webpage" | "post-weblog" => "website",
        "manuscript" => "unpublished",
        "patent" => "patent",
        "standard" => "standard",
        "motion_picture" | "broadcast" => "video",
        "map" => "map",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn fields(value: Value) -> CitableFields {
        let Value::Object(map) = value else { unreachable!() };
        CitableFields::new(map)
    }


    #[test]
    fn languages_are_a_code_list_and_a_missing_title_is_refused() {
        for untitled in [
            fields(json!({"type": "book", "author": [{"family": "Vale", "given": "Ada"}]})),
            fields(json!({"type": "book", "title": "  \n ", "author": [{"family": "Vale", "given": "Ada"}]})),
        ] {
            assert!(!writable(&untitled));
            assert_eq!(document(&[untitled]), Err(CitationError::MissingDetails));
        }

        let first = fields(json!({
            "type": "software",
            "title": "Invented gauge",
            "author": [{"family": "Vale", "given": "Ada"}],
            "language": "en-US, fr_CA; en, English, und, zz, xyz"
        }));
        let second = fields(json!({
            "type": "book",
            "title": "Invented ledger",
            "author": [{"family": "Fen", "given": "Rowan"}],
            "language": "English"
        }));
        let text = document(&[first, second]).unwrap();
        assert!(text.contains("\n  languages:\n    - \"en\"\n    - \"fr\"\n"), "{text}");
        assert!(!text.contains("languages: \""), "{text}");
        assert_eq!(text.matches("languages:").count(), 1);
        assert!(!text.contains("English"), "{text}");
    }

    #[test]
    fn cff_requires_titles_and_lists_language_codes() {
        assert!(!writable(&fields(json!({"author":[{"family":"Vale"}]}))));
        for title in ["Two lamps", "海", "<i>Vale</i>", r#"<span class="nocase">X</span>"#] {
            for (language, code) in [("en-US", "en"), ("fra", "fra"), ("zh-Hans", "zh")] {
                let record = fields(json!({"title":title,"author":[{"family":"Vale"}],"language":language}));
                let text = document(&[record]).unwrap();
                assert!(text.contains(&format!("languages:\n    - \"{code}\"")), "{text}");
            }
        }
        for title in [Value::Null, json!("  ")] {
            let record = fields(json!({"title":title,"author":[{"family":"Vale"}]}));
            assert!(!writable(&record));
            assert!(document(&[record]).is_err());
        }
    }

    #[test]
    fn a_name_keeps_its_particle_and_a_range_or_season_its_first_year() {
        for (issued, year) in [
            (json!({"date-parts": [[2019], [2021]]}), "2019"),
            (json!({"date-parts": [[2020, 21]]}), "2020"),
            (json!({"raw": "2020-05-04"}), "2020"),
        ] {
            let text = document(&[fields(json!({
                "type": "book",
                "title": "Invented tides",
                "author": [
                    {"family": "Berg", "given": "Ada", "non-dropping-particle": "van der"},
                    {"family": "Beethoven", "given": "Ludwig", "dropping-particle": "van"}
                ],
                "issued": issued
            }))])
            .unwrap();
            assert!(text.contains(&format!("\n  year: {year}\n")), "{text}");
            assert!(!text.contains("date-published"), "{text}");
            assert!(text.contains(
                "  - family-names: \"Berg\"\n    given-names: \"Ada\"\n    name-particle: \"van der\"\n  - family-names: \"Beethoven\"\n    given-names: \"Ludwig\"\n    name-particle: \"van\"\n"
            ), "{text}");
        }
    }

    #[test]
    fn a_reference_is_the_work_and_its_preferred_citation_and_others_are_references() {
        let first = fields(json!({
            "type": "article-journal",
            "title": "Invented tides: a \"study\"",
            "author": [{"family": "Doe", "given": "Jane"}, {"literal": "Example Collective"}],
            "container-title": "Journal of Invented Studies",
            "volume": "12",
            "page": "101-118",
            "DOI": "10.5555/invented.1",
            "issued": {"date-parts": [[2026, 3, 14]]}
        }));
        let second = fields(
            json!({"type": "book", "title": "A book of seasons", "editor": [{"family": "Roe", "given": "Rafael"}], "issued": {"date-parts": [[2025]]}}),
        );
        let text = document(&[first, second]).unwrap();
        assert_eq!(
            text,
            "cff-version: 1.2.0\n\
             message: \"If you use this work, please cite it as below.\"\n\
             title: \"Invented tides: a \\\"study\\\"\"\n\
             authors:\n  - family-names: \"Doe\"\n    given-names: \"Jane\"\n  - name: \"Example Collective\"\n\
             doi: \"10.5555/invented.1\"\n\
             preferred-citation:\n  type: article\n  title: \"Invented tides: a \\\"study\\\"\"\n\
             \x20 authors:\n    - family-names: \"Doe\"\n      given-names: \"Jane\"\n    - name: \"Example Collective\"\n\
             \x20 journal: \"Journal of Invented Studies\"\n  volume: \"12\"\n  doi: \"10.5555/invented.1\"\n\
             \x20 start: \"101\"\n  end: \"118\"\n  year: 2026\n  date-published: \"2026-03-14\"\n\
             references:\n  - type: book\n    title: \"A book of seasons\"\n\
             \x20   authors:\n      - family-names: \"Roe\"\n        given-names: \"Rafael\"\n    year: 2025\n"
        );
        assert_eq!(
            document(&[fields(json!({"type": "book", "title": "Nobody"}))]),
            Err(CitationError::MissingDetails)
        );
    }
}

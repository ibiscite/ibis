use super::*;

pub(super) const SOURCE: Catalogue = Catalogue::service(ID, OnlineService::OpenLibrary, &["openlibrary.org"]);

pub(super) fn record(http: &Http, isbn: &str) -> Result<Value, EngineError> {
    let mut endpoint = http.endpoint("https://openlibrary.org/api/books")?;
    let key = format!("ISBN:{isbn}");
    endpoint
        .query_pairs_mut()
        .append_pair("bibkeys", &key)
        .append_pair("jscmd", "data")
        .append_pair("format", "json");
    let reply = metadata(http, &endpoint, JSON)?;
    project(&reply, isbn)
}

fn project(reply: &Value, isbn: &str) -> Result<Value, EngineError> {
    let book = reply.get(format!("ISBN:{isbn}")).ok_or_else(not_found)?;
    let mut record = json!({"type":"book", "title":book["title"], "ISBN":isbn});
    if let (Some(title), Some(subtitle)) = (book["title"].as_str(), book["subtitle"].as_str())
        && !subtitle.trim().is_empty()
    {
        record["title"] = json!(format!(
            "{}: {}",
            title.trim_end().trim_end_matches(':'),
            subtitle.trim()
        ));
    }

    record["author"] = json!(
        array(&book["authors"])
            .filter_map(|author| author["name"].as_str().map(person))
            .collect::<Vec<_>>()
    );
    if let Some(publisher) = array(&book["publishers"]).find_map(|publisher| publisher["name"].as_str()) {
        record["publisher"] = json!(publisher);
    }
    if let Some(date) = book["publish_date"].as_str() {
        record["issued"] = json!({"raw":date});
    }
    let mut record = normalize_record(record, &format!("isbn:{isbn}"))?;
    let names: Vec<_> = array(&book["authors"])
        .filter_map(|author| author["name"].as_str())
        .collect();
    if differs(&names, book["by_statement"].as_str().unwrap_or_default()) {
        record[AUTHORS_DIFFER] = json!(true);
    }
    Ok(record)
}

/// Whether the title page's `statement` names someone `authors` lacks, or
/// `authors` has one person twice, as with and without `Jr.`. Who is missing
/// can't be read from it: it is free text.
fn differs(authors: &[&str], statement: &str) -> bool {
    use ibis_core::search::normalize;
    const OTHER: [&str; 20] = [
        "and",
        "by",
        "dr",
        "ed",
        "edited",
        "eds",
        "foreword",
        "ii",
        "iii",
        "illustrated",
        "introduction",
        "iv",
        "jr",
        "ph",
        "phd",
        "prof",
        "professor",
        "sr",
        "the",
        "with",
    ];
    let listed: Vec<_> = authors.iter().flat_map(|name| words(name)).map(normalize).collect();
    // Behind a semicolon stand those who illustrated or translated it.
    let page = statement.split(';').next().unwrap_or_default();
    let missing = words(page)
        .filter(|word| word.chars().count() > 1 && word.starts_with(char::is_uppercase))
        .map(normalize)
        .any(|word| !listed.contains(&word) && !OTHER.contains(&word.as_str()));
    let mut people = std::collections::BTreeSet::new();
    let twice = authors.iter().map(|name| person(name)).any(|mut person| {
        if let Some(parts) = person.as_object_mut() {
            parts.remove("suffix");
        }
        !people.insert(person.to_string())
    });
    missing || twice
}

fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn separate_subtitles_follow_the_book_title() {
        let reply = json!({"ISBN:123":{"title":"Dunes","subtitle":" A Field Guide "}});
        assert_eq!(project(&reply, "123").unwrap()["title"], "Dunes: A Field Guide");
    }

    #[test]
    fn a_title_page_that_names_other_authors_is_said() {
        let differs = |authors: &[&str], statement: &str| {
            let authors: Vec<_> = authors.iter().map(|name| json!({"name":name})).collect();
            let reply = json!({"ISBN:123":{"title":"Dunes","authors":authors,"by_statement":statement}});
            let record = project(&reply, "123").unwrap();
            assert_eq!(record["author"].as_array().map_or(0, Vec::len), authors.len());
            crate::online::authors_differ(&record)
        };
        assert!(differs(&["R. Ada Vale"], "R. Ada Vale, Bo Fen."));
        assert!(differs(&[], "Bo Fen"));
        // One person is listed twice.
        assert!(differs(&["Ada C. Vale", "Ada C. Vale Jr."], "Ada C. Vale, Jr."));
        assert!(!differs(
            &["Ada Vale", "Bo Fén"],
            "by Ada Vale and Bo Fen ; edited by the authors."
        ));
        assert!(!differs(&["Ada Vale"], ""));
    }

    #[test]
    fn full_publication_dates_are_parsed() {
        let reply = json!({"ISBN:123":{"title":"Dunes","publish_date":"October 27, 2009"}});
        let record = project(&reply, "123").unwrap();
        assert_eq!(record["issued"], json!({"date-parts":[[2009, 10, 27]]}));
    }
}

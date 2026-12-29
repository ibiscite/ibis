use super::*;

pub(super) const SOURCE: Catalogue = Catalogue {
    id: ID,
    access: Access::Search(OnlineService::Crossref, search),
    hosts: &["doi.org", "api.crossref.org", "data.crosscite.org", "api.datacite.org"],
};

pub(super) fn isbn_record(http: &Http, isbn: &str) -> Result<Value, EngineError> {
    let mut endpoint = http.endpoint("https://api.crossref.org/works")?;
    endpoint
        .query_pairs_mut()
        .append_pair("filter", &format!("isbn:{isbn}"))
        .append_pair("rows", "20");
    let result = metadata(http, &endpoint, JSON)?;
    isbn_record_from(&result, isbn)
}

fn isbn_record_from(result: &Value, isbn: &str) -> Result<Value, EngineError> {
    let mut matches = array(&result["message"]["items"]).filter(|record| {
        matches!(
            record["type"].as_str(),
            Some("book" | "monograph" | "edited-book" | "reference-book")
        ) && array(&record["ISBN"]).filter_map(Value::as_str).any(|id| {
            ibis_core::identifier::parse_query(id)
                .is_some_and(|identifier| identifier.kind == "isbn" && identifier.value == isbn)
        })
    });
    let mut record = matches.next().ok_or_else(not_found)?.clone();
    if matches.next().is_some() {
        return Err(EngineError::because(ErrorCode::BadInput, ErrorReason::AmbiguousKey));
    }
    record["ISBN"] = json!(isbn);
    normalize_record(record, &format!("isbn:{isbn}"))
}

pub(super) const DOI_SOURCES: [&Catalogue; 2] = [&SOURCE, &lookup_openalex::SOURCE];

pub(super) fn doi_record(http: &Http, doi: &str) -> Result<Value, EngineError> {
    let [registry, fallback] = DOI_SOURCES;
    let mut endpoint = http.endpoint(&format!("https://{}/", registry.hosts[0]))?;
    doi_path(&mut endpoint, doi)?;
    let response = http.get(&endpoint, CSL)?;
    let mut record = if response.status().is_redirection() {
        let next = location(&response, "location", &endpoint).ok_or_else(service)?;
        // Only one hop, to a registry other than the resolver itself.
        // Http checks the scheme, port, credentials and service again.
        let host = next.host_str().ok_or_else(service)?;
        if host == registry.hosts[0] {
            return Err(service());
        }
        if !registry.hosts.contains(&host) {
            // Never follow the redirect. Ask only about the original DOI.
            if fallback.switch().is_some_and(|service| http.allows(service)) {
                match lookup_openalex::by_doi(http, doi) {
                    Err(error) if error.code == ErrorCode::NotFound => {}
                    result => return result,
                }
            }
            return Err(EngineError::because(
                ErrorCode::SourceUnavailable,
                ErrorReason::OnlineDoiRegistry,
            ));
        }
        metadata(http, &next, CSL)?
    } else {
        metadata_response(response)?
    };
    if record.is_object() {
        // The registry's DOI wins only when it names another work, as an
        // alias does; otherwise the DOI keeps the case it was asked in.
        let returned = record["DOI"].as_str().and_then(public_doi);
        if returned.is_none_or(|returned| Some(returned) == public_doi(doi)) {
            record["DOI"] = json!(doi);
        }
        calm_names(&mut record);
    }
    normalize_record(record, doi)
}

/// Older records keep a byline in capitals, as the page printed it: "WATSON".
/// Write the names as names when every family name is that way, so that one
/// short name or an acronym among others stays.
fn calm_names(record: &mut Value) {
    let shouted = |name: &str| name.chars().any(char::is_alphabetic) && !name.chars().any(char::is_lowercase);
    for role in ["author", "editor", "translator"] {
        let Some(people) = record.get_mut(role).and_then(Value::as_array_mut) else {
            continue;
        };
        let families: Vec<&str> = people.iter().filter_map(|person| person["family"].as_str()).collect();
        if !families.iter().all(|name| shouted(name)) || !families.iter().any(|name| name.chars().count() > 3) {
            continue;
        }
        for person in people {
            // Two letters of a given name are initials: "JD".
            for (part, initials) in [("family", 1), ("given", 2)] {
                if let Some(name) = person[part].as_str().filter(|name| shouted(name)) {
                    person[part] = json!(calm(name, initials));
                }
            }
        }
    }
}

/// `name` with capitals only where each word starts, and in words of up to
/// `initials` letters.
fn calm(name: &str, initials: usize) -> String {
    let words = name.split_inclusive(|letter: char| !letter.is_alphabetic());
    let calmed = words.map(|word| {
        if word.chars().filter(|letter| letter.is_alphabetic()).count() <= initials {
            return word.to_owned();
        }
        let mut calm = String::with_capacity(word.len());
        for letter in word.chars() {
            if calm.is_empty() || calm == "Mc" {
                calm.push(letter);
            } else {
                calm.extend(letter.to_lowercase());
            }
        }
        calm
    });
    calmed.collect()
}

pub(super) fn updates(
    http: &Http,
    doi: &str,
) -> Result<(RetractionStatus, Vec<WorkUpdate>, later_citations::Facts), Limited> {
    use RetractionStatus::*;
    use later_citations::Facts;
    if public_doi(doi).is_none() {
        return Ok((InvalidDoi, Vec::new(), Facts::default()));
    }
    let result = (|| {
        let mut endpoint = http.endpoint("https://api.crossref.org/works/")?;
        doi_path(&mut endpoint, doi)?;
        http.get(&endpoint, JSON)
    })();
    // Transport errors are per-DOI findings. Only a 429 stops the batch.
    match result {
        Ok(response) if response.status().as_u16() == 429 => Err(Limited),
        Ok(response) if response.status().as_u16() == 404 => Ok((NoCrossrefRecord, Vec::new(), Facts::default())),
        Ok(response) => Ok(match metadata_response(response) {
            Ok(body) if body["message"].is_object() => {
                let (status, updates) = project(&body["message"], doi);
                (status, updates, Facts::read(&body["message"], doi))
            }
            _ => (CouldNotCheck, Vec::new(), Facts::default()),
        }),
        _ => Ok((CouldNotCheck, Vec::new(), Facts::default())),
    }
}

pub(super) fn project(message: &Value, doi: &str) -> (RetractionStatus, Vec<WorkUpdate>) {
    let mut updates = BTreeSet::new();
    for (field, is_notice) in [("updated-by", false), ("update-to", true)] {
        for update in array(&message[field]) {
            if let Some(kind) = update["type"].as_str().and_then(update_kind) {
                let related_doi = ["/DOI", "/updated/DOI", "/doi"]
                    .into_iter()
                    .filter_map(|path| update.pointer(path).and_then(doi_value))
                    .find(|related| related != doi);
                updates.insert(WorkUpdate {
                    kind,
                    is_notice,
                    related_doi,
                });
            }
        }
    }
    for (field, kind, is_notice) in [
        ("is-retracted-by", UpdateKind::Retracted, false),
        ("is-retraction-of", UpdateKind::Retracted, true),
        ("is-corrected-by", UpdateKind::Corrected, false),
        ("is-correction-of", UpdateKind::Corrected, true),
        ("has-expression-of-concern", UpdateKind::Concern, false),
        ("is-expression-of-concern-for", UpdateKind::Concern, true),
    ] {
        for update in array(&message["relation"][field]) {
            updates.insert(WorkUpdate {
                kind,
                is_notice,
                related_doi: doi_value(&update["id"]).filter(|related| related != doi),
            });
        }
    }
    let linked: BTreeSet<_> = updates
        .iter()
        .filter(|update| update.related_doi.is_some())
        .map(|update| (update.kind, update.is_notice))
        .collect();
    updates.retain(|update| update.related_doi.is_some() || !linked.contains(&(update.kind, update.is_notice)));
    let updates: Vec<_> = updates.into_iter().collect();
    (RetractionStatus::listed(&updates), updates)
}

pub(super) fn update_kind(kind: &str) -> Option<UpdateKind> {
    let kind = kind.to_ascii_lowercase().replace([' ', '_'], "-");
    match kind.as_str() {
        "retraction" => Some(UpdateKind::Retracted),
        "partial-retraction" => Some(UpdateKind::PartiallyRetracted),
        "withdrawal" | "removal" => Some(UpdateKind::Withdrawn),
        "correction" | "erratum" | "corrigendum" | "clarification" | "addendum" => Some(UpdateKind::Corrected),
        "expression-of-concern" => Some(UpdateKind::Concern),
        "reinstatement" => Some(UpdateKind::Reinstated),
        _ => None,
    }
}

/// The works Crossref lists for a grant.
pub(crate) struct Granted {
    pub choices: Vec<LookupChoice>,
    /// Works it sent that don't show this number and funder, or can't be used.
    #[allow(dead_code, reason = "abilities stand on it, and any of them can go")]
    pub unmatched: usize,
    /// Whether these are all the works it found.
    pub complete: bool,
}

/// Crossref's award.number filter can match approximately. Verify the
/// deposited number and, when requested, the DOI on that same funder.
/// <https://github.com/CrossRef/rest-api-doc#dot-filters>
/// Only a whole answer with an empty list says that there are none.
pub(super) fn by_grant(http: &Http, grant: &grant::Grant) -> Result<Granted, EngineError> {
    // Long contributor lists can exceed the metadata body limit. Keep
    // the limit and the same filter, reducing only the number of works.
    let mut sizes = ["100", "20", "5"].into_iter().peekable();
    let reply = loop {
        let rows = sizes.next().ok_or_else(service)?;
        let mut endpoint = http.endpoint("https://api.crossref.org/works")?;
        endpoint
            .query_pairs_mut()
            .append_pair("filter", &grant.filter())
            .append_pair("rows", rows)
            .append_pair(
                "select",
                "DOI,type,title,author,editor,translator,ISBN,issued,container-title,volume,issue,page,publisher,funder",
            );
        match metadata(http, &endpoint, JSON) {
            Err(error) if error.code == ErrorCode::ResourceLimit && sizes.peek().is_some() => continue,
            // A missing page or an empty body is not Crossref's answer about a grant.
            Err(error) if error.code == ErrorCode::NotFound => return Err(service()),
            result => break result?,
        }
    };
    let message = &reply["message"];
    let items = message["items"].as_array().ok_or_else(service)?;
    let total = message["total-results"].as_u64().ok_or_else(service)?;
    let mut unmatched = 0;
    let mut seen = BTreeSet::new();
    let mut choices = Vec::new();
    for item in items.iter().take(100) {
        if item["type"] == "grant" {
            continue;
        }
        let Some(doi) = item["DOI"].as_str().and_then(public_doi) else {
            unmatched += 1;
            continue;
        };
        if seen.contains(&doi) {
            continue;
        }
        let mut grants = Vec::new();
        for agency in array(&item["funder"]) {
            let funder_doi = agency["DOI"].as_str().and_then(grant::funder_doi);
            if grant.funder.is_some() && grant.funder != funder_doi {
                continue;
            }
            let Some(number) = array(&agency["award"])
                .filter_map(Value::as_str)
                .map(str::trim)
                .find(|number| *number == grant.number)
            else {
                continue;
            };
            let funder = agency["name"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty() && !s.chars().any(char::is_control))
                .map(str::to_owned);
            let evidence = GrantMatch {
                source: OnlineService::Crossref,
                number: number.to_owned(),
                funder,
                funder_doi,
            };
            if !grants.contains(&evidence) {
                grants.push(evidence);
            }
        }
        if grants.is_empty() {
            unmatched += 1;
            continue;
        }
        let mut work = item.clone();
        work.as_object_mut().ok_or_else(service)?.remove("funder");
        work["DOI"] = json!(doi);
        if let Some(isbn) = work["ISBN"]
            .as_array()
            .and_then(|ids| ids.iter().find_map(Value::as_str))
        {
            work["ISBN"] = json!(isbn);
        }
        let Ok(record) = normalize_record(work, &doi) else {
            unmatched += 1;
            continue;
        };
        seen.insert(doi);
        choices.push(LookupChoice {
            record,
            open_pdf: None,
            grants,
        });
    }
    Ok(Granted {
        choices,
        unmatched,
        complete: total <= items.len() as u64,
    })
}

fn search(http: &Http, query: &str) -> Result<Vec<Value>, EngineError> {
    let reply = bibliographic(http, query, "DOI,title,author,issued,page,container-title")?;
    Ok(array(&reply["message"]["items"])
        .filter_map(|item| {
            let doi = item["DOI"].as_str().and_then(public_doi)?;
            let title = array(&item["title"]).find_map(Value::as_str)?;
            let mut record = json!({"title":title, "DOI":doi});
            if let Some(journal) = array(&item["container-title"]).find_map(Value::as_str) {
                record["container-title"] = json!(journal);
            }
            for field in ["author", "issued", "page"] {
                if !item[field].is_null() {
                    record[field] = item[field].clone();
                }
            }
            Some(record)
        })
        .collect())
}

fn bibliographic(http: &Http, query: &str, fields: &str) -> Result<Value, EngineError> {
    let mut endpoint = http.endpoint("https://api.crossref.org/works")?;
    endpoint
        .query_pairs_mut()
        .append_pair("query.bibliographic", query)
        .append_pair("rows", "5")
        .append_pair("select", fields);
    metadata(http, &endpoint, JSON)
}

/// Whether doi.org knows `doi`. Only a 429 stops the batch.
pub(super) fn resolves(http: &Http, doi: &str) -> Result<bool, Limited> {
    let Ok(mut endpoint) = http.endpoint("https://doi.org/api/handles/") else {
        return Ok(true);
    };
    if doi_path(&mut endpoint, doi).is_err() {
        return Ok(true);
    }
    match http.get(&endpoint, JSON).map(|response| response.status().as_u16()) {
        Ok(429) => Err(Limited),
        Ok(404) => Ok(false),
        // A transport error is not evidence that the DOI is wrong.
        _ => Ok(true),
    }
}

/// Crossref's DOI for a work with exactly this title and year, if just one has it.
pub(super) fn missing_doi(http: &Http, title: &str, year: i64) -> Result<Option<String>, EngineError> {
    let body = bibliographic(http, title, "DOI,title,issued")?;
    let wanted = plain(title);
    let found: Vec<String> = array(&body["message"]["items"])
        .filter(|item| {
            array(&item["title"])
                .filter_map(Value::as_str)
                .any(|candidate| plain(candidate) == wanted)
                && year_of(item) == Some(year)
        })
        .filter_map(|item| item["DOI"].as_str().and_then(public_doi))
        .collect();
    Ok(match found.as_slice() {
        [doi] => Some(doi.clone()),
        _ => None,
    })
}

fn year_of(item: &Value) -> Option<i64> {
    item.pointer("/issued/date-parts/0/0").and_then(Value::as_i64)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_byline_in_capitals_is_written_as_names() {
        let people = |names: &[(&str, &str)]| -> Value {
            let people = names
                .iter()
                .map(|(family, given)| json!({"family":family, "given":given}));
            json!({"author": people.collect::<Vec<_>>()})
        };
        for (sent, written) in [
            (
                people(&[
                    ("WICKLOW", "J. D."),
                    ("O'FEN-LARK", "RUI"),
                    ("LI", "JD"),
                    ("MCVALE", "Ada"),
                ]),
                people(&[
                    ("Wicklow", "J. D."),
                    ("O'Fen-Lark", "Rui"),
                    ("Li", "JD"),
                    ("McVale", "Ada"),
                ]),
            ),
            // One acronym or short name among others is as it should be.
            (
                people(&[("ATLAS", "A."), ("Fen", "RUI")]),
                people(&[("ATLAS", "A."), ("Fen", "RUI")]),
            ),
            (people(&[("NG", "A.")]), people(&[("NG", "A.")])),
            (json!({"title":"No names"}), json!({"title":"No names"})),
        ] {
            let mut record = sent;
            calm_names(&mut record);
            assert_eq!(record, written);
        }
    }

    #[test]
    fn an_isbn_must_select_one_book_even_if_chapters_have_the_same_number() {
        let isbn = "9780000000422";
        let book = json!({"type":"monograph","title":["Lantern Atlas"],"ISBN":[isbn]});
        let chapter = json!({"type":"book-chapter","title":["Light"],"ISBN":[isbn]});
        let found = |items: Value| isbn_record_from(&json!({"message":{"items":items}}), isbn);
        assert_eq!(found(json!([chapter])).unwrap_err().code, ErrorCode::NotFound);
        assert_eq!(found(json!([chapter, book])).unwrap()["title"], "Lantern Atlas");
        assert_eq!(
            found(json!([book, book])).unwrap_err().reason,
            Some(ErrorReason::AmbiguousKey)
        );
    }
}

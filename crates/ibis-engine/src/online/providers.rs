use super::*;

pub(super) fn searchers() -> impl Iterator<Item = (OnlineService, super::SearchWorks)> {
    CATALOGUES.iter().filter_map(|source| match source.access {
        Access::Search(service, search) => Some((service, search)),
        _ => None,
    })
}

/// The works `accept` takes, from the first switched-on service that has
/// any `prefer` also takes: Crossref's bibliographic search, then OpenAlex's.
/// Failing that, the first service's that `accept` takes. Each is a CSL
/// record. `Ok(None)` when every service asked answered without one. Each
/// service asked is added to `asked`.
pub(crate) fn search_works(
    http: &Http,
    query: &str,
    accept: impl Fn(&Value) -> bool,
    prefer: impl Fn(&Value) -> bool,
    asked: &mut Vec<OnlineService>,
    cancel: &Cancellation,
) -> Result<Option<(Vec<Value>, OnlineService)>, EngineError> {
    // No service is named as asked for text that is never sent.
    place::may_leave(query)?;
    let mut unreached = None;
    let mut fallback = None;
    for (service, search) in searchers() {
        if !http.allows(service) {
            continue;
        }
        cancel.check()?;
        asked.push(service);
        match search(http, query) {
            Ok(records) => {
                let accepted: Vec<_> = records.into_iter().filter(|record| accept(record)).collect();
                if accepted.iter().any(&prefer) {
                    return Ok(Some((accepted, service)));
                }
                if !accepted.is_empty() && fallback.is_none() {
                    fallback = Some((accepted, service));
                }
            }
            Err(error) => unreached = Some(error),
        }
    }
    match unreached {
        _ if fallback.is_some() => Ok(fallback),
        _ if asked.is_empty() => Err(EngineError::because(
            ErrorCode::SourceUnavailable,
            ErrorReason::OnlineServiceOff,
        )),
        Some(error) => Err(error),
        None => Ok(None),
    }
}

/// Words that stand before a family name and belong to it.
const PARTICLES: [&str; 22] = [
    "af", "al", "d'", "da", "de", "del", "della", "den", "der", "di", "do", "dos", "du", "el", "la", "le", "ten",
    "ter", "van", "vom", "von", "zu",
];

/// `Vale Jr.` and `Vale, Jr.` without what follows the family name, and that.
fn suffixed(name: &str) -> Option<(&str, &str)> {
    let (rest, last) = name.rsplit_once([' ', ','])?;
    let rest = rest.trim_end_matches([' ', ',']);
    is_suffix(last).then_some((rest, last))
}

fn is_suffix(word: &str) -> bool {
    let word = word.strip_suffix('.').unwrap_or(word);
    matches!(word, "Jr" | "Sr" | "II" | "III" | "IV" | "2nd" | "3rd" | "4th")
}

pub(crate) fn person(name: &str) -> Value {
    let name = name.trim();
    if ibis_core::model::names_a_group(name) {
        return json!({"literal":name});
    }
    let with = |mut person: Value, suffix: &str| {
        person["suffix"] = json!(suffix);
        person
    };
    // `Pius II` has no family name.
    if let Some((rest, suffix)) = suffixed(name) {
        return if rest.contains(' ') {
            with(person(rest), suffix)
        } else {
            json!({"literal":name})
        };
    }
    if let Some((family, given)) = name.split_once(',') {
        let given = given.trim();
        // `Vale, Jr., Ada`
        if let Some((suffix, given)) = given.split_once(',').filter(|(first, _)| is_suffix(first.trim())) {
            return with(json!({"family":family.trim(), "given":given.trim()}), suffix.trim());
        }
        if let Some((family, suffix)) = suffixed(family.trim()) {
            return with(json!({"family":family, "given":given}), suffix);
        }
    }

    if let Some((family, given)) = name.split_once(',') {
        json!({"family":family.trim(), "given":given.trim()})
    } else if let Some((given, family)) = name.rsplit_once(' ') {
        // A byline that runs an initial into the family name: "Aidan N.Gomez".
        // `St.John` is one name.
        let initials = |text: &str| text.split(['.', '-']).all(|part| part.chars().count() < 2);
        if let Some((initial, rest)) = family.rsplit_once('.')
            && initials(initial)
            && rest.chars().next().is_some_and(char::is_uppercase)
        {
            return json!({"family":rest, "given":format!("{given} {initial}.")});
        }
        // `José Ortega y Gasset` has both names.
        let mut before = given.rsplitn(3, ' ');
        if let (Some("y"), Some(first), Some(given)) = (before.next(), before.next(), before.next()) {
            return json!({"family":format!("{first} y {family}"), "given":given});
        }
        if given.split(' ').all(|word| PARTICLES.contains(&word)) {
            return json!({"family":family, "non-dropping-particle":given});
        }
        // `Jan van der Quill` is van der Quill, as Zotero writes it.
        let start = (given.char_indices().rev())
            .filter(|&(at, _)| at == 0 || given[..at].ends_with(' '))
            .take_while(|(_, first)| first.is_lowercase())
            .last();
        match start {
            Some((at, _)) if at > 0 => {
                json!({"family":family, "given":given[..at].trim_end(), "non-dropping-particle":&given[at..]})
            }
            _ => json!({"family":family, "given":given}),
        }
    } else {
        json!({"literal":name})
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_small_word_before_the_family_name_belongs_to_it() {
        let parts = |name: &str| {
            let person = super::person(name);
            ["given", "non-dropping-particle", "family"].map(|part| person[part].as_str().unwrap_or("").to_owned())
        };
        assert_eq!(parts("Jan van der Quill"), ["Jan", "van der", "Quill"]);
        assert_eq!(parts("Ada B. Vale"), ["Ada B.", "", "Vale"]);
        assert_eq!(parts("ada de Vale"), ["ada de", "", "Vale"]);
        assert_eq!(parts("Ada St.John"), ["Ada", "", "St.John"]);
        assert_eq!(parts("Ada N.Vale"), ["Ada N.", "", "Vale"]);
    }

    #[test]
    fn what_follows_a_family_name_is_not_one() {
        let parts = |name: &str| {
            let person = super::person(name);
            let part = |part: &str| person[part].as_str().unwrap_or("").to_owned();
            ["given", "non-dropping-particle", "family", "suffix"].map(part)
        };
        let jr = ["Ada C.", "", "Vale", "Jr."];
        for name in [
            "Ada C. Vale Jr.",
            "Ada C. Vale, Jr.",
            "Vale, Ada C., Jr.",
            "Vale, Jr., Ada C.",
            "Vale Jr., Ada C.",
        ] {
            assert_eq!(parts(name), jr, "{name}");
        }
        assert_eq!(parts("Ada Vale III"), ["Ada", "", "Vale", "III"]);
        assert_eq!(parts("Jan van der Quill Sr"), ["Jan", "van der", "Quill", "Sr"]);
        assert_eq!(parts("Ada B. V."), ["Ada B.", "", "V.", ""]);
        assert_eq!(parts("van Quill"), ["", "van", "Quill", ""]);
        assert_eq!(parts("Ada Vale y Fen"), ["Ada", "", "Vale y Fen", ""]);
        for name in ["Vale", "Vale II"] {
            assert_eq!(super::person(name), serde_json::json!({"literal":name}));
        }
    }

    #[test]
    fn group_authors_keep_their_full_names() {
        for name in [
            "Vale Health Organization",
            "Lantern Collaboration",
            "Dune Research Consortium",
        ] {
            assert_eq!(super::person(name), serde_json::json!({"literal":name}));
        }
    }

    #[test]
    fn an_initial_run_into_the_family_name_joins_the_given_names() {
        assert_eq!(
            super::person("Aidan N.Gomez"),
            serde_json::json!({"family":"Gomez","given":"Aidan N."})
        );
        assert_eq!(
            super::person("Ada Fen"),
            serde_json::json!({"family":"Fen","given":"Ada"})
        );
        assert_eq!(
            super::person("Ada St.john"),
            serde_json::json!({"family":"St.john","given":"Ada"})
        );
    }
}

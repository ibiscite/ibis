use super::*;

pub(super) fn declare_search(method: Method, subcommand: Command) -> Command {
    let flag = flags(method);
    subcommand
    .about("Find references")
    .arg(Arg::new("explain").long("explain").action(ArgAction::SetTrue)
        .help("Print how the query was parsed to stderr"))
    .arg(Arg::new("keys").long("keys").action(ArgAction::SetTrue)
        .conflicts_with("json").help("Print only citation keys, one per line in rank order, with the page --shorthand read"))
    .after_help("Examples:\n  ibis search lantern\n  ibis search 'a:garcia y:2019..2021 sort:-year' --file refs.bib --explain\n  ibis search lantern --file refs.bib --json | jq '.data.hits[].item.object.data.csl.title'")
    .arg(
        Arg::new("query")
            .value_name("QUERY")
            .allow_hyphen_values(true)
            .required_unless_present_any(["tag", "collection"])
            .help("Words, quoted phrases, or filters such as a:, #tag, in:, y: and sort:"),
    )
    .arg(flag("tag", "NAME"))
    .arg(flag("collection", "NAME_OR_KEY"))
    .arg(flag("limit", "N").value_parser(search_limit).allow_negative_numbers(true)
        .help("Return at most N results, from 1 to 1000"))
    .arg(
        Arg::new("shorthand")
            .long("shorthand")
            .action(ArgAction::SetTrue)
            .help("Read a signal before the words (\"see\") and a page after them (\"417\"), as the picker does"),
    )
}

pub(super) fn search<R: BufRead>(run: Run<'_, R>) -> Result<Step, Failure> {
    let Run {
        engine,
        matches,
        args,
        names,
        mode,
        out,
        cancel,
        ..
    } = run;
    let query = args.get_one::<String>("query").map_or("", String::as_str);
    let limit = *args
        .get_one::<usize>("limit")
        .ok_or(EngineError::new(ErrorCode::Usage))?;
    let tag = args.get_one::<String>("tag");
    let collection = args.get_one::<String>("collection");
    if query.trim().is_empty() && tag.is_none() && collection.is_none() {
        return Err(Failure::new(ErrorCode::Usage, cli("cli-search-words-needed", &[])));
    }
    let result = explain(
        engine
            .search(
                ibis_engine::request::SearchRequest {
                    query: query.into(),
                    limit,
                    tag: tag.cloned(),
                    collection: collection.cloned(),
                    libraries: None,
                    display: None,
                    context: None,
                    interpret_locator: args.get_flag("shorthand"),
                },
                cancel,
            )
            .map(|answer| answer.map_data(Response::Engine)),
        |EngineError { code, .. }| match code {
            ErrorCode::BadInput if query.len() > 64 * 1024 => cli("cli-search-words-too-long", &[]),
            code => human::code_sentence(code),
        },
    )?;
    let libraries = engine.libraries().map_err(Failure::from)?;
    let Response::Engine(Reply::Search(search)) = &result.data else {
        return Err(EngineError::new(ErrorCode::Internal).into());
    };
    let more = search.more_matches;
    let unread = &search.unread;
    // A failed refresh has its own note below. A library that left entries out gets the
    // general note, which explains the exit status; a field warning stays in `libraries`.
    let left_out = search.source_health.findings.iter().any(|finding| match finding {
        ibis_engine::health::SourceFinding::RefreshFailed { .. } => false,
        ibis_engine::health::SourceFinding::SourceWarnings { library, .. } => libraries.libraries.iter().any(|info| {
            &info.id == library
                && (info.cut_short
                    || !info.duplicate_keys.is_empty()
                    || !info.damaged_keys.is_empty()
                    || info.warnings.iter().any(|warning| {
                        matches!(
                            warning.code,
                            ibis_engine::WarningCode::Syntax
                                | ibis_engine::WarningCode::DuplicateKey
                                | ibis_engine::WarningCode::RepeatedKey
                                | ibis_engine::WarningCode::WorkLimit
                        )
                    }))
        }),
    });
    let mut notes = human::search_notes(&search.source_health, &libraries.libraries, names);
    if left_out {
        let found = search.hits.iter().filter_map(|hit| hit.item.object.as_record());
        let keys = found.filter_map(|record| record.citation_key().ok().flatten());
        notes.extend(engine.repeated(keys.map(str::to_owned).collect(), Some(query)));
    }
    if args.get_flag("explain") {
        notes.push(format!("Parsed query {}", json!(search.parsed_query)));
    }
    notes.extend(
        search
            .ignored
            .iter()
            .map(|issue| ibis_engine::catalogue::query_issue(issue, &issue.token)),
    );
    if !unread.is_empty()
        && search.hits.is_empty()
        && args.get_flag("keys")
        && let Some(line) = ibis_engine::unread_summary(unread, ibis_core::contract::Language::English)
    {
        notes.push(line);
    }

    let mut result = if args.get_flag("keys") {
        notes.extend(search.collections.iter().map(human::collection_match));
        let hits = &search.hits;
        let keys: Vec<_> = hits
            .iter()
            .filter_map(|hit| match &hit.item.object {
                LibraryObject::Record(record) => record
                    .citation_keys
                    .first()
                    .map(|key| key.value.as_str())
                    .filter(|key| !key.is_empty()),
                _ => None,
            })
            .collect();
        let missing = hits.len() - keys.len();
        let mut ambiguous = 0;
        let mut emitted = std::collections::BTreeSet::new();
        let keys: Vec<_> = keys
            .into_iter()
            .filter(|key| {
                if engine
                    .show(&ShowRequest {
                        item: ItemSelector::Key((*key).to_owned()),
                    })
                    .is_err()
                {
                    ambiguous += 1;
                    false
                } else {
                    emitted.insert(*key)
                }
            })
            .collect();
        if ambiguous > 0 {
            notes.push(
                ibis_engine::catalogue::text("cli-ambiguous-search-keys", None, &[("count", &ambiguous.to_string())])
                    .unwrap_or_default(),
            );
        }
        if missing > 0 {
            notes.push(cli(
                "cli-search-keyless",
                &[
                    ("count", &missing.to_string()),
                    ("plural", if missing == 1 { "one" } else { "other" }),
                    ("query", &human::quoted(query)),
                    ("libraries", &library_options(matches)),
                ],
            ));
        }
        // Whichever hit is cited, it is cited with what was typed around the words.
        let typed = search.shorthand.as_ref();
        let place = typed
            .and_then(|typed| typed.locator.as_ref())
            .map(|place| keys::place(place.locator.term, &place.locator.value, Some(&place.typed)))
            .transpose()?;
        let before = typed.and_then(|typed| typed.prefix.as_deref());
        let lines = keys
            .iter()
            .map(|key| keys::line(key, place.as_deref(), before))
            .collect::<Result<Vec<_>, _>>()?;
        let text = lines.join("\n");
        let mut result = result;
        result.text = Some(text);
        result
    } else {
        human::with_summary(result, matches.get_flag("json"), holdings(engine), names, out)
    };
    if mode.stderr_terminal() && more {
        notes.push(if limit < 1000 {
            cli(
                "cli-search-more",
                &[
                    ("count", &limit.to_string()),
                    ("plural", if limit == 1 { "one" } else { "other" }),
                    ("next", &(limit * 2).min(1000).to_string()),
                ],
            )
        } else {
            cli("cli-search-narrow", &[("count", &limit.to_string())])
        });
    }
    // What nobody finds may be in an entry that was left out.
    let nothing = matches!(&result.data, Response::Engine(Reply::Search(search)) if search.hits.is_empty());
    result.source_findings = left_out && nothing;
    Ok(Step::Done(Box::new(Execution::Noted(result, notes))))
}

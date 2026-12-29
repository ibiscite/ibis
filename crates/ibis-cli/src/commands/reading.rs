use super::*;

pub(super) fn declare_entry(_: Method, subcommand: Command) -> Command {
    subcommand
        .about("Print a reference's original BibTeX entry, with what it needs to stand alone")
        .after_help(
            "The entry comes as written, key included, with its @string, crossref and xdata.\n\n\
         Example:\n  ibis entry vale2024lanterns --file refs.bib >> thesis.bib",
        )
        .arg(
            Arg::new("key")
                .value_name("KEY")
                .required(true)
                .help("The citation key of the reference"),
        )
}

pub(super) fn entry<R: BufRead>(run: Run<'_, R>) -> Result<Step, Failure> {
    let Run {
        engine,
        matches,
        args,
        names,
        out,
        cancel,
        method,
        ..
    } = run;
    let key = args.get_one::<String>("key").cloned().unwrap_or_default();
    let result = dispatch(engine, method, &json!({"item":{"by":"key","value":key}}), cancel)
        .map_err(|error| key_failure(engine, matches, &key, error, libraries_open(engine)))?;
    Ok(Step::Done(Box::new(Execution::Result(
        human::with_summary(result, matches.get_flag("json"), holdings(engine), names, out),
        None,
    ))))
}

pub(super) fn declare_outline(_: Method, subcommand: Command) -> Command {
    subcommand
        .after_help("Example:\n  ibis attachments vale2024lanterns\n  ibis read vale2024lanterns --pages 3-5")
        .args(reference_args())
}

pub(super) fn outline<R: BufRead>(run: Run<'_, R>) -> Result<Step, Failure> {
    let Run {
        engine,
        matches,
        args,
        names,
        out,
        cancel,
        method,
        ..
    } = run;
    let (mut params, key) = match args.get_one::<String>("id") {
        Some(id) => (
            json!({"item":{"by":"id","value":explain(parse_json(id.as_bytes()), |_| cli("cli-id-help", &[]))?}}),
            None,
        ),
        None => {
            let key = args.get_one::<String>("key").cloned().unwrap_or_default();
            (json!({"item":{"by":"key","value":key}}), Some(key))
        }
    };
    if method == Method::Highlights {
        params["style"] = json!(args.get_one::<String>("style"));
        params["from"] = json!(args.get_one::<u32>("from"));
    }
    let result = dispatch(engine, method, &params, cancel).map_err(|error| match &key {
        Some(key) => key_failure(engine, matches, key, error, libraries_open(engine)),
        None if error.code == ErrorCode::NotFound => Failure::explained(error, cli("cli-id-not-found", &[])),
        None if error.code == ErrorCode::BadInput => Failure::explained(error, cli("cli-id-help", &[])),
        None => Failure::from(error),
    })?;
    Ok(Step::Done(Box::new(Execution::Result(
        human::with_summary(result, matches.get_flag("json"), holdings(engine), names, out),
        None,
    ))))
}

pub(super) fn declare_highlights(method: Method, subcommand: Command) -> Command {
    let flag = flags(method);
    subcommand
    .about("Print the highlights and notes made on a reference in Zotero")
    .after_help(
        "Each marked passage comes with its page and a citation ready to paste, 100 at a time.\n\n\
         Examples:\n  ibis highlights vale2024lanterns\n  ibis highlights vale2024lanterns --style chicago-author-date --from 100",
    )
    .args(reference_args())
    .arg(flag("style", "STYLE"))
    .arg(flag("from", "N"))
}

pub(super) fn declare_read(method: Method, subcommand: Command) -> Command {
    let flag = flags(method);
    subcommand
        .about("Print up to five pages of an attachment's text")
        .after_help(
            "Pages are the file's own pages, and only when Ibis could check where they begin.\n\n\
         Examples:\n  ibis read vale2024lanterns --pages 3-5\n  ibis read vale2024lanterns --offset 32768",
        )
        .arg(attachment_arg())
        .arg(
            Arg::new("pages")
                .long("pages")
                .value_name("RANGE")
                .value_parser(page_range)
                .help("The pages to read, like 3 or 3-5; at most five are read at once"),
        )
        .arg(flag("offset", "N"))
}

/// The attachment named on the command line: its id, or the citation key of a
/// reference with one attachment to read.
fn attachment(
    engine: &Backend<'_>,
    matches: &ArgMatches,
    args: &ArgMatches,
    cancel: &Cancellation,
) -> Result<String, Failure> {
    let named = args.get_one::<String>("attachment").cloned().unwrap_or_default();
    if named.starts_with("att:") {
        return Ok(named);
    }
    let listed = dispatch(
        engine,
        Method::Outline,
        &json!({"item":{"by":"key","value":named}}),
        cancel,
    )
    .map_err(|error| key_failure(engine, matches, &named, error, libraries_open(engine)))?;
    let Response::Engine(Reply::Outline(listed)) = listed.data else {
        return Err(EngineError::new(ErrorCode::Internal).into());
    };
    let all = listed.value.attachments;
    let mut readable = all
        .iter()
        .filter(|attachment| attachment.text == ibis_engine::TextAvailability::Available);
    match (readable.next(), readable.next(), all.as_slice()) {
        (Some(one), None, _) | (None, _, [one]) => Ok(one.id.clone()),
        (None, _, []) => Err(Failure::new(
            ErrorCode::NotFound,
            cli("cli-no-attachment", &[("key", &human::field(&named))]),
        )),
        _ => Err(Failure::new(
            ErrorCode::BadInput,
            cli(
                "cli-several-attachments",
                &[("key", &human::field(&named)), ("libraries", &library_options(matches))],
            ),
        )),
    }
}

pub(super) fn read<R: BufRead>(run: Run<'_, R>) -> Result<Step, Failure> {
    let Run {
        engine,
        matches,
        args,
        names,
        out,
        cancel,
        method,
        ..
    } = run;
    let attachment = attachment(engine, matches, args, cancel)?;
    let params = if method == Method::Read {
        let pages = args.get_one::<(u32, u32)>("pages");
        json!({
            "attachment": attachment,
            "first_page": pages.map(|pages| pages.0),
            "last_page": pages.map(|pages| pages.1),
            "offset": args.get_one::<usize>("offset"),
        })
    } else {
        json!({"attachment": attachment, "query": args.get_one::<String>("query"), "quotation": args.get_flag("quotation")})
    };
    let mut result = explain(dispatch(engine, method, &params, cancel), |error| match error.code {
        ErrorCode::NotFound => cli("cli-attachment-not-found", &[]),
        ErrorCode::BadInput if method == Method::FindIn && args.get_flag("quotation") => {
            cli("cli-find-quotation-words", &[])
        }
        ErrorCode::BadInput if method == Method::FindIn => cli("cli-find-in-words", &[]),
        code => human::code_sentence(code),
    })?;
    if !matches.get_flag("json")
        && let Response::Engine(Reply::Read(data)) = &result.data
    {
        result.text = Some(human::read_summary(&data.value, &library_options(matches)));
    }
    if method == Method::FindIn
        && args.get_flag("keys")
        && let Response::Engine(Reply::FindIn(found)) = &result.data
    {
        let (text, notes) = found_lines(&found.value)?;
        result.text = Some(text);
        return Ok(Step::Done(Box::new(Execution::Noted(result, notes))));
    }
    Ok(Step::Done(Box::new(Execution::Result(
        human::with_summary(result, matches.get_flag("json"), holdings(engine), names, out),
        None,
    ))))
}

pub(super) fn declare_find_in(_: Method, subcommand: Command) -> Command {
    subcommand
        .about("Find short passages of an attachment that hold some words")
        .after_help(
            "Examples:\n  ibis find vale2024lanterns \"brass lantern\"\n  \
             ibis find vale2024lanterns \"brass lantern\" --keys | ibis cite --keys-from -",
        )
        .arg(attachment_arg())
        .arg(
            Arg::new("query")
                .value_name("WORDS")
                .required(true)
                .help("The words to find, ignoring case; quote several words"),
        )
        .arg(
            Arg::new("quotation")
                .long("quotation")
                .action(ArgAction::SetTrue)
                .conflicts_with("keys")
                .help("Compare a quotation with this edition and show exact and approximate passages for review"),
        )
        .arg(
            Arg::new("keys")
                .long("keys")
                .action(ArgAction::SetTrue)
                .conflicts_with("json")
                .help("Print only the citation key and the page to cite, one line per page"),
        )
}

pub(super) fn declare_quote(method: Method, subcommand: Command) -> Command {
    let flag = flags(method);
    subcommand
        .about("Find and quote words from a PDF with their page citation")
        .after_help("Example:\n  ibis quote vale2024lanterns \"brass lantern\" --page 417")
        .arg(attachment_arg())
        .arg(
            Arg::new("quote")
                .value_name("WORDS")
                .required(true)
                .help("The exact words to quote"),
        )
        .arg(flag("pdf_page", "N"))
        .arg(flag("page", "LABEL"))
        .arg(flag("style", "STYLE"))
}

/// The reference once for each page that has the words, as `cite --keys-from` reads it, and what
/// to tell the person beside it.
fn found_lines(found: &ibis_engine::FindInResult) -> Result<(String, Vec<String>), Failure> {
    let Some(key) = found.citekey.as_deref().filter(|key| !key.is_empty()) else {
        return Err(Failure::new(ErrorCode::NotFound, cli("cli-find-in-keyless", &[])));
    };
    let mut notes = Vec::new();
    if let Some(notice) = &found.notice {
        notes.push(notice.clone());
    } else if found.passages.is_empty() {
        notes.push(cli("cli-find-in-none", &[]));
    }
    if found.passages.iter().any(|passage| passage.cite_page.is_none()) {
        notes.push(cli("cli-find-in-unnumbered", &[]));
    }
    if !found.complete {
        notes.push(cli("cli-find-in-more", &[("count", &found.passages.len().to_string())]));
    }
    let mut lines = Vec::new();
    for passage in &found.passages {
        let place = passage
            .cite_page
            .as_deref()
            .map(|page| keys::place(LocatorTerm::Page, page, None))
            .transpose()?;
        let line = keys::line(key, place.as_deref(), None)?;
        if !lines.contains(&line) {
            lines.push(line);
        }
    }
    Ok((lines.join("\n"), notes))
}

pub(super) fn quote<R: BufRead>(run: Run<'_, R>) -> Result<Step, Failure> {
    let Run {
        engine,
        matches,
        args,
        cancel,
        ..
    } = run;
    Ok(Step::Ask(json!({
        "attachment": attachment(engine, matches, args, cancel)?,
        "quote": args.get_one::<String>("quote"),
        "pdf_page": args.get_one::<u32>("pdf-page"),
        "page": args.get_one::<String>("page"),
        "style": args.get_one::<String>("style"),
    })))
}

pub(super) fn declare_page_image(method: Method, subcommand: Command) -> Command {
    let flag = flags(method);
    subcommand
        .after_help(
            "Draws pages wherever Ibis can: on Linux that takes Poppler.\n\nExample:\n  ibis page-image vale2024lanterns 3 --width 1200 --json",
        )
        .arg(attachment_arg())
        .arg(
            Arg::new("pdf-page")
                .value_name("PAGE")
                .required(true)
                .value_parser(clap::value_parser!(u32).range(1..))
                .help("The file's own page number, from 1"),
        )
        .arg(flag("width", "PIXELS"))
}

pub(super) fn page_image<R: BufRead>(run: Run<'_, R>) -> Result<Step, Failure> {
    let Run {
        engine,
        matches,
        args,
        cancel,
        ..
    } = run;
    Ok(Step::Ask(json!({
        "attachment": attachment(engine, matches, args, cancel)?,
        "pdf_page": args.get_one::<u32>("pdf-page"),
        "width": args.get_one::<u32>("width"),
    })))
}

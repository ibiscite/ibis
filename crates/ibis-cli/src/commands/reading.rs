use super::*;

pub(super) fn declare_entry(subcommand: Command) -> Command {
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

pub(super) fn declare_outline(subcommand: Command) -> Command {
    subcommand
        .after_help("Example:\n  ibis attachments vale2024lanterns\n  ibis read ATTACHMENT --pages 3-5")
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
         Examples:\n  ibis read ATTACHMENT --pages 3-5\n  ibis read ATTACHMENT --offset 32768",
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
    let attachment = args.get_one::<String>("attachment").cloned().unwrap_or_default();
    let params = if method == Method::Read {
        let pages = args.get_one::<(u32, u32)>("pages");
        json!({
            "attachment": attachment,
            "first_page": pages.map(|pages| pages.0),
            "last_page": pages.map(|pages| pages.1),
            "offset": args.get_one::<usize>("offset"),
        })
    } else {
        json!({"attachment": attachment, "query": args.get_one::<String>("query")})
    };
    let result = explain(dispatch(engine, method, &params, cancel), |error| match error.code {
        ErrorCode::NotFound => cli("cli-attachment-not-found", &[]),
        ErrorCode::BadInput if method == Method::FindIn => cli("cli-find-in-words", &[]),
        code => human::code_sentence(code),
    })?;
    Ok(Step::Done(Box::new(Execution::Result(
        human::with_summary(result, matches.get_flag("json"), holdings(engine), names, out),
        None,
    ))))
}

pub(super) fn declare_find_in(subcommand: Command) -> Command {
    subcommand
        .about("Find short passages of an attachment that hold some words")
        .after_help("Example:\n  ibis find ATTACHMENT \"brass lantern\"")
        .arg(attachment_arg())
        .arg(
            Arg::new("query")
                .value_name("WORDS")
                .required(true)
                .help("The words to find, ignoring case; quote several words"),
        )
}

pub(super) fn declare_quote(method: Method, subcommand: Command) -> Command {
    let flag = flags(method);
    subcommand
        .about("Find and quote words from a PDF with their page citation")
        .after_help("Example:\n  ibis quote ATTACHMENT \"brass lantern\" --page 417")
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

pub(super) fn quote<R: BufRead>(run: Run<'_, R>) -> Result<Step, Failure> {
    let Run { args, .. } = run;
    Ok(Step::Ask(json!({
        "attachment": args.get_one::<String>("attachment"),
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
            "Draws pages wherever Ibis can: on Linux that takes Poppler.\n\nExample:\n  ibis page-image ATTACHMENT 3 --width 1200 --json",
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
    let Run { args, .. } = run;
    Ok(Step::Ask(json!({
        "attachment": args.get_one::<String>("attachment"),
        "pdf_page": args.get_one::<u32>("pdf-page"),
        "width": args.get_one::<u32>("width"),
    })))
}

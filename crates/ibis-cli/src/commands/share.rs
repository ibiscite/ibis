use super::*;

pub(super) fn declare_share(subcommand: Command) -> Command {
    subcommand
    .about("Make a pack of references to send: a reading list, BibTeX, RIS, CSV and optional attached files")
    .after_help(
        "The pack includes reading lists in plain text, Markdown and HTML.\n\
         Use References.bib in Pandoc or Quarto, or import it into a reference manager.\n\
         Upload References.ris or References.csv to a course reading list or library reserves system.\n\
         Add --pdfs to include an Attachments folder with each reference's files, and --numbered\n\
         to number the reading list and start each file's name with its number.\n\
         The metadata omits library notes, annotations and private links. Without --to, preview the pack.\n\n\
         Examples:\n  \
         ibis pack vale2024lanterns fen2023clouds --pdfs\n  \
         ibis pack vale2024lanterns fen2023clouds --pdfs --numbered --to \"Reading pack.zip\"\n  \
         ibis pack --keys-from keys.txt --style ieee --folder --to pack\n  \
         ibis pack --document paper.qmd --file library.bib --folder --to pack",
    )
    .arg(
        Arg::new("keys")
            .value_name("KEY")
            .num_args(1..)
            .required_unless_present_any(["keys-from", "document"])
            .conflicts_with_all(["keys-from", "document"])
            .help("Citation keys of the references, in order"),
    )
    .arg(
        Arg::new("keys-from").long("keys-from").value_name("FILE")
            .value_parser(clap::value_parser!(PathBuf))
            .conflicts_with("document")
            .help("Read one citation key per line from FILE, or - for stdin; ignore blanks and # comments"),
    )
    .arg(
        Arg::new("document")
            .long("document")
            .value_name("MANUSCRIPT")
            .value_parser(clap::value_parser!(PathBuf))
            .help("Share the references cited in this manuscript"),
    )
    .arg(
        Arg::new("to")
            .long("to")
            .value_name("PATH")
            .value_parser(clap::value_parser!(PathBuf))
            .help("Write the pack here, a new zip file or with --folder a new folder; nothing there is replaced"),
    )
    .arg(
        Arg::new("pdfs")
            .long("pdfs")
            .visible_alias("attachments")
            .action(ArgAction::SetTrue)
            .help("Add attached files, PDFs and any other type, from the library folder or Zotero's folders. They are copied as they are, including anything inside them."),
    )
    .arg(
        Arg::new("numbered")
            .long("numbered")
            .action(ArgAction::SetTrue)
            .help("Number the reading list and start each attached file's name with its number"),
    )
    .arg(
        Arg::new("folder")
            .long("folder")
            .action(ArgAction::SetTrue)
            .help("Write a plain folder instead of a zip file"),
    )
    .arg(
        Arg::new("sources")
            .long("sources")
            .action(ArgAction::SetTrue)
            .help("Make a source pack: add Sources.csv with the last online checks, Wayback snapshots and access dates kept on this computer"),
    )
    .args(bib_dialect_args())
    .arg(
        Arg::new("style")
            .long("style")
            .value_name("STYLE_ID")
            .help("The CSL style of the reading list, default apa; list them with: ibis styles"),
    )
    .arg(
        Arg::new("locale")
            .long("locale")
            .value_name("LOCALE")
            .help("Language of the reading list, such as de-DE; default the style's own"),
    )
}

pub(super) fn share<R: BufRead>(run: Run<'_, R>) -> Result<Step, Failure> {
    let Run {
        engine,
        matches,
        args,
        input,
        cancel,
        method,
        ..
    } = run;
    let keys = match args.get_one::<PathBuf>("keys-from") {
        Some(path) if path == Path::new("-") => keys::read(input)?,
        Some(path) => keys::file(path)?,
        None => args
            .get_many::<String>("keys")
            .into_iter()
            .flatten()
            .map(|key| KeyItem::from(key.as_str()))
            .collect(),
    };
    let destination = args
        .get_one::<PathBuf>("to")
        .map(std::path::absolute)
        .transpose()
        .map_err(|_| EngineError::because(ErrorCode::BadInput, ErrorReason::DestinationUnwritable))?;
    let document = args
        .get_one::<PathBuf>("document")
        .map(std::path::absolute)
        .transpose()
        .map_err(|_| EngineError::because(ErrorCode::BadInput, ErrorReason::DocumentCitations))?;
    let mut params = json!({
        "style": args.get_one::<String>("style"),
        "output_locale": args.get_one::<String>("locale"),
        "pdfs": args.get_flag("pdfs"),
        "numbered": args.get_flag("numbered"),
        "folder": args.get_flag("folder"),
        "sources": args.get_flag("sources"),
        "destination": destination,
        "dialect": bib_dialect(args),
    });
    if let Some(document) = document {
        params["document"] = json!(document);
    } else {
        params["items"] = json!(
            keys.iter()
                .map(|item| json!({"by":"key","value":item.key}))
                .collect::<Vec<_>>()
        );
    }
    let result = dispatch(engine, method, &params, cancel).map_err(|error| match error.reason {
        Some(ErrorReason::UnknownStyle) => Failure::explained(
            error,
            unknown_style(args.get_one::<String>("style").map_or("", String::as_str)),
        ),
        Some(ErrorReason::UnknownLocale) => Failure::explained(
            error,
            cli(
                "cli-locale-unknown",
                &[(
                    "locale",
                    &human::field(args.get_one::<String>("locale").map_or("", String::as_str)),
                )],
            ),
        ),
        Some(ErrorReason::DestinationExists | ErrorReason::DestinationUnwritable) => Failure::from(error),
        _ => failed_citation_key(engine, matches, &keys, error),
    })?;
    let Response::Engine(Reply::Share(share)) = &result.data else {
        return Err(EngineError::new(ErrorCode::Internal).into());
    };
    let labels: Vec<&str> = if share.value.document_keys.is_empty() {
        keys.iter().map(|item| item.key.as_str()).collect()
    } else {
        share.value.document_keys.iter().map(String::as_str).collect()
    };
    let (text, notes) = human::share_report(&share.value, &labels, destination.as_deref());
    let mut result = result;
    if !matches.get_flag("json") {
        result.text = Some(text);
    }
    Ok(Step::Done(Box::new(Execution::Noted(result, notes))))
}

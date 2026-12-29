use super::*;
use ibis_engine::UploadState;

pub(super) fn declare_share(_: Method, subcommand: Command) -> Command {
    subcommand
        .about("Make a pack of references to send: a reading list, BibTeX, RIS, CSV and optional attached files")
        .after_help(
            "The pack includes reading lists in plain text, Markdown and HTML.\n\
         Use References.bib in Pandoc or Quarto, or import it into a reference manager.\n\
         Upload References.ris or References.csv to a course reading list or library reserves system.\n\
         Add --pdfs to include an Attachments folder with each reference's files, and --numbered\n\
         to number the reading list and start each file's name with its number.\n\
         The metadata omits library notes, annotations and links to files on this computer; web links\n\
         go along as they are. Without --to, preview the pack.\n\n\
         Examples:\n  \
         ibis pack vale2024lanterns fen2023clouds --pdfs\n  \
         ibis pack vale2024lanterns fen2023clouds --pdfs --numbered --to \"Reading pack.zip\"\n  \
         ibis pack --keys-from keys.txt --style ieee --folder --to pack\n  \
         ibis pack --document paper.qmd --file library.bib --folder --to pack",
        )
        .args(chosen_references())
        .arg(
            Arg::new("to")
                .long("to")
                .value_name("PATH")
                .value_parser(clap::value_parser!(PathBuf))
                .help("Write the pack here, a new zip file or with --folder a new folder; nothing there is replaced"),
        )
        .arg(
            Arg::new("folder")
                .long("folder")
                .action(ArgAction::SetTrue)
                .help("Write a plain folder instead of a zip file"),
        )
        .args(pack_options())
}

/// Which references a pack holds.
fn chosen_references() -> [Arg; 3] {
    [
        Arg::new("keys")
            .value_name("KEY")
            .num_args(1..)
            .required_unless_present_any(["keys-from", "document"])
            .conflicts_with_all(["keys-from", "document"])
            .help("Citation keys of the references, in order"),
        Arg::new("keys-from")
            .long("keys-from")
            .value_name("FILE")
            .value_parser(clap::value_parser!(PathBuf))
            .conflicts_with("document")
            .help("Read one citation key per line from FILE, or - for stdin; ignore blanks and # comments"),
        Arg::new("document")
            .long("document")
            .value_name("MANUSCRIPT")
            .value_parser(clap::value_parser!(PathBuf))
            .help("Share the references cited in this manuscript"),
    ]
}

/// What goes into a pack beside the references.
fn pack_options() -> Vec<Arg> {
    let mut options = vec![
        Arg::new("pdfs")
            .long("pdfs")
            .visible_alias("attachments")
            .action(ArgAction::SetTrue)
            .help("Add attached files, PDFs and any other type, from the library folder or Zotero's folders. They are copied as they are, including anything inside them."),
        Arg::new("numbered")
            .long("numbered")
            .action(ArgAction::SetTrue)
            .help("Number the reading list and start each attached file's name with its number"),
        Arg::new("sources")
            .long("sources")
            .action(ArgAction::SetTrue)
            .help("Make a source pack: add Sources.csv with the last online checks, Wayback snapshots and access dates kept on this computer"),
        Arg::new("style")
            .long("style")
            .value_name("STYLE_ID")
            .help("The CSL style of the reading list, default apa; list them with: ibis styles"),
        Arg::new("locale")
            .long("locale")
            .value_name("LOCALE")
            .help("Language of the reading list, such as de-DE; default the style's own"),
    ];
    options.extend(bib_dialect_args());
    options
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
    let destination = args
        .get_one::<PathBuf>("to")
        .map(std::path::absolute)
        .transpose()
        .map_err(|_| EngineError::because(ErrorCode::BadInput, ErrorReason::DestinationUnwritable))?;
    let (keys, mut params) = asked_pack(args, input)?;
    params["folder"] = json!(args.get_flag("folder"));
    params["destination"] = json!(destination);
    let result =
        dispatch(engine, method, &params, cancel).map_err(|error| unpacked(engine, matches, args, &keys, error))?;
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

/// The pack the arguments ask for, and the keys they name.
fn asked_pack<R: BufRead>(args: &ArgMatches, input: &mut R) -> Result<(Vec<KeyItem>, Value), Failure> {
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
    let document = chosen(args, "document")
        .map_err(|_| EngineError::because(ErrorCode::BadInput, ErrorReason::DocumentCitations))?;
    let mut params = json!({
        "style": args.get_one::<String>("style"),
        "output_locale": args.get_one::<String>("locale"),
        "pdfs": args.get_flag("pdfs"),
        "numbered": args.get_flag("numbered"),
        "sources": args.get_flag("sources"),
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
    Ok((keys, params))
}

/// Why there is no pack, naming what the arguments got wrong.
fn unpacked(
    engine: &Backend<'_>,
    matches: &ArgMatches,
    args: &ArgMatches,
    keys: &[KeyItem],
    error: EngineError,
) -> Failure {
    match error.reason {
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
        _ => failed_citation_key(engine, matches, keys, error),
    }
}

pub(super) fn declare_upload(_: Method, subcommand: Command) -> Command {
    subcommand
        .about("Upload a pack of references to Zenodo, as a draft only you can publish, or to a secret GitHub Gist")
        .after_help(
            "Ibis first shows who receives which files, then asks. Save the service's token with ibis accounts.\n\
             A Zenodo draft stays private until you publish it there. A Gist holds only the text files, and\n\
             anyone with its link can read it. Without a terminal to ask in, Ibis only shows the list.\n\n\
             Examples:\n  \
             ibis upload vale2024lanterns fen2023clouds --to gist\n  \
             ibis upload --document paper.qmd --file library.bib --to zenodo --pdfs",
        )
        .args(chosen_references())
        .arg(
            Arg::new("to")
                .long("to")
                .value_name("SERVICE")
                .required(true)
                .value_parser(["zenodo", "zenodo-sandbox", "gist"])
                .help("Where the pack goes; zenodo-sandbox is Zenodo's test site, with accounts of its own"),
        )
        .args(pack_options())
}

pub(super) fn upload<R: BufRead>(run: Run<'_, R>) -> Result<Step, Failure> {
    let Run {
        engine,
        matches,
        args,
        input,
        mode,
        cancel,
        method,
        ..
    } = run;
    let (keys, pack) = asked_pack(args, input)?;
    let params = json!({"pack": pack, "to": args.get_one::<String>("to")});
    let refused = |error| unpacked(engine, matches, args, &keys, error);
    let json = matches.get_flag("json");
    if json || !mode.stdin_terminal() || !mode.stderr_terminal() {
        // Nobody can answer here, so this only shows the pack.
        let mut result = dispatch(engine, method, &params, cancel).map_err(refused)?;
        if !json && let Response::Engine(Reply::Upload(preview)) = &result.data {
            let mut text = human::upload_preview(&preview.value);
            if preview.value.ready {
                text.push('\n');
                text.push_str(&cli("cli-upload-terminal", &[]));
            }
            result.text = Some(text);
        }
        return Ok(Step::Done(Box::new(Execution::Result(result, None))));
    }
    // The person at this terminal is asked by this process, about files only it holds.
    let Backend::Local(engine) = engine else {
        return Err(EngineError::new(ErrorCode::Internal).into());
    };
    let request = serde_json::from_value(params).map_err(|_| EngineError::new(ErrorCode::Internal))?;
    let review = engine.review_upload(&request, cancel).map_err(refused)?;
    let shown = human::upload_preview(&review.preview);
    let source_findings = !review.source_health.is_ok();
    let (text, exit_code) = if !review.preview.ready {
        (shown, ExitCode::Findings)
    } else {
        eprintln!("{shown}");
        if super::online::agreed(input, &cli("cli-upload-ask", &[])) {
            let sent = review.send(engine, cancel).map_err(refused)?;
            let exit_code = match sent.state {
                UploadState::Complete => ExitCode::Ok,
                UploadState::Partial | UploadState::Unknown => ExitCode::Unconfirmed,
            };
            (human::uploaded(&sent), exit_code)
        } else {
            (cli("cli-upload-kept", &[]), ExitCode::Ok)
        }
    };
    Ok(Step::Done(Box::new(Execution::Result(
        DispatchResult {
            data: Response::Local(Value::Null),
            text: Some(text),
            source_findings,
            exit_code,
        },
        None,
    ))))
}

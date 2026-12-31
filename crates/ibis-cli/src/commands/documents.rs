use super::*;

pub(super) fn declare_project(_: Method, subcommand: Command) -> Command {
    subcommand
        .after_help(
            "Each exact key is reported as in the file, missing, repeated, doubtful or not checkable.\n\
         Name a library too, and a key whose entry disagrees with it is flagged.\n\n\
         Examples:\n  \
         ibis project thesis.bib vale2024lanterns fen2023clouds\n  \
         ibis project thesis.bib vale2024lanterns --file refs.bib --json",
        )
        .arg(
            Arg::new("bib")
                .value_name("BIB_FILE")
                .required(true)
                .value_parser(clap::value_parser!(PathBuf))
                .help("The project's own .bib file"),
        )
        .arg(
            Arg::new("keys")
                .value_name("KEY")
                .required(true)
                .num_args(1..)
                .help("Citation keys, exactly as the document uses them"),
        )
}

pub(super) fn project<R: BufRead>(run: Run<'_, R>) -> Result<Step, Failure> {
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
    let path = chosen(args, "bib")?.unwrap_or_default();
    let keys: Vec<&String> = args.get_many::<String>("keys").into_iter().flatten().collect();
    let result = dispatch(
        engine,
        method,
        &json!({
            "path":path,"keys":keys,
        }),
        cancel,
    )?;
    Ok(Step::Done(Box::new(Execution::Result(
        human::with_summary(result, matches.get_flag("json"), holdings(engine), names, out),
        None,
    ))))
}

pub(super) fn declare_check(method: Method, subcommand: Command) -> Command {
    let flag = flags(method);
    let quotation = ibis_engine::abilities::for_quotation();
    let examples = quotation.map_or(String::new(), |ability| {
        format!("ibis check --{} 10.5555/invented.1 < quotation.txt\n  ", ability.id)
    });
    let alternatives = ["library", "item"].into_iter().chain(quotation.map(|a| a.id));
    let mut sample = String::new();
    let mut extra = String::new();
    let mut companions = Vec::new();
    for ability in ibis_engine::abilities::file_checks() {
        if let Some(example) = ability.after_help {
            sample.push_str(example);
            sample.push_str("\n  ");
        }
        extra.push_str(&format!(", or plain text with --{}", ability.id));
        let conflicts = ["online", "set", "quotes"]
            .into_iter()
            .chain(quotation.map(|a| a.id))
            .chain(["item", "library"]);
        companions.push(
            Arg::new(ability.id)
                .long(ability.id)
                .value_name(ability.id.to_ascii_uppercase())
                .value_parser(clap::value_parser!(PathBuf))
                .conflicts_with_all(conflicts)
                .help(ability.docs),
        );
    }
    let optional = quotation.into_iter().flat_map(|ability| {
        let confirm = format!("confirm-{}", ability.id);
        [
            Arg::new(ability.id)
                .long(ability.id)
                .value_name("DOI")
                .conflicts_with_all(["document", "online", "quotes", "set", "item", "library"])
                .help(ability.docs),
            Arg::new(confirm.clone())
                .long(confirm)
                .value_name("TOKEN")
                .requires(ability.id)
                .help(ability.after_help.unwrap_or_default()),
        ]
    });
    subcommand
    .about("Check a manuscript's citations before it builds or is shared, or a library online")
    .after_help(format!(
        "Each problem is named at its line and column: keys no library holds or holds twice,\n\
         damaged citations and, with --set, keys the reference set lacks and records that changed\n\
         since it was written. Exit 0 means no problems in the markers read. Exit 1 means findings.\n\n\
         In Python (.py) # comments and Rust (.rs) // and /* */ comments, use bracketed Pandoc\n\
         citations such as [@vale2024, p. 12]. The local check skips strings and code and flags\n\
         numeric pages outside the range recorded in your library.\n\n\
         With no library named, the .bib the manuscript names (\\bibliography, bibliography:, or\n\
         #bibliography) is the library.\n\n\
         With --online, one named check runs against the manuscript's cited references (retractions,\n\
         links, open-access), every open library (--library) or one DOI or link (--item). identifiers\n\
         and names suggest changes to a library and print a diff; nothing is written.\n\n\
         Examples:\n  \
         ibis check thesis.md\n  \
         {sample}ibis check thesis.md --file library.bib\n  \
         ibis check model.py --file library.bib\n  \
         ibis check thesis.tex --set references.json --quotes --json\n  \
         {examples}ibis check --online retractions --item 10.5555/invented.1\n  \
         ibis check --online identifiers --library --file refs.bib",
    ))
    .arg(
        Arg::new("document")
            .value_name("MANUSCRIPT")
            .required_unless_present_any(alternatives)
            .value_parser(clap::value_parser!(PathBuf))
            .help(format!("A Markdown, Quarto, R Markdown, LaTeX, Typst, Word, OpenDocument, Python or Rust file{extra}. Ibis never changes it.")),
    )
    .args(companions)
    .arg(flag("set", "SET_FILE").conflicts_with("online").value_parser(clap::value_parser!(PathBuf)))
    .arg(flag("citation", "KEY").requires("set"))
    .arg(flag("quotes", "").conflicts_with("online"))
    .args(optional)
    .arg(
        Arg::new("online")
            .long("online")
            .value_name("CHECK")
            .value_parser(Targets(Method::online_options().filter(|(_, method)| public_actions().any(|m| m == *method)).collect()))
            .help("Ask an online service: identifiers, retractions, links, open-access or names"),
    )
    .arg(Arg::new("library").long("library").action(ArgAction::SetTrue).requires("online")
        .conflicts_with_all(["document", "item"]).help("With --online: check every open library"))
    .arg(Arg::new("item").long("item").value_name("DOI_OR_URL").requires("online")
        .conflicts_with("document").help("With --online: check this one DOI, or link for links"))
}

/// Keep stdin out of both the shared daemon's requests and the process arguments.
pub(crate) fn check_quotation(
    engine: &Engine,
    id: &str,
    doi: &str,
    args: &ArgMatches,
    input: &mut impl BufRead,
) -> Result<Execution, Failure> {
    // Allow four UTF-8 bytes per character and a trailing CRLF.
    const MAX_BYTES: usize = ibis_engine::abilities::MAX_QUOTATION_CHARS * 4 + 2;
    let mut quote = String::new();
    let size = input
        .take(MAX_BYTES as u64 + 1)
        .read_to_string(&mut quote)
        .map_err(|_| EngineError::new(ErrorCode::BadInput))?;
    if size > MAX_BYTES {
        return Err(EngineError::new(ErrorCode::BadInput).into());
    }
    let (data, text, found) = engine.check_quotation(
        quote.trim(),
        doi,
        args.get_one::<String>(&format!("confirm-{id}")).map(String::as_str),
        &Cancellation::default(),
    )?;
    let mut result = success(data, Some(text));
    result.exit_code = ExitCode::from_check(!found);
    Ok(Execution::Result(local(result), None))
}

pub(super) fn check<R: BufRead>(run: Run<'_, R>) -> Result<Step, Failure> {
    let Run {
        engine,
        matches,
        unread_bibliography,
        args,
        names,
        out,
        cancel,
        method,
        ..
    } = run;
    let mut params = json!({"document": chosen(args, "document")?.unwrap_or_default()});
    if let Some(set) = chosen(args, "set")? {
        params["set"] = json!(set);
        if let Some(key) = args.get_one::<String>("citation") {
            params["citation"] = json!(key);
        }
    }
    if args.get_flag("quotes") {
        params["quotes"] = json!(true);
    }
    let mut result = dispatch(engine, method, &params, cancel)?;
    if !unread_bibliography.is_empty()
        && let Response::Engine(Reply::Check(data)) = &mut result.data
    {
        data.value.note_unread_bibliography(unread_bibliography);
        result.exit_code = ExitCode::from_check(data.value.settled());
    }
    let json = matches.get_flag("json");
    // Exit code 1 only ever means that the check found something.
    if let Response::Engine(Reply::Check(data)) = &result.data
        && let ibis_engine::CheckResult::Refused { file, reason } = data.value
    {
        if !json {
            return Err(Failure::new(
                ErrorCode::SourceUnavailable,
                human::check_refusal(file, reason),
            ));
        }
        result.exit_code = ExitCode::SourceUnavailable;
    }
    Ok(Step::Done(Box::new(Execution::Result(
        human::with_summary(result, json, holdings(engine), names, out),
        None,
    ))))
}

pub(super) fn declare_verify(method: Method, subcommand: Command) -> Command {
    let flag = flags(method);
    subcommand
        .arg(
            Arg::new("text")
                .value_name("TEXT")
                .help("Citations or a reference list, or a text file that holds one. Omit to read stdin."),
        )
        .arg(flag("online", ""))
        .arg(flag("search", "").requires("online"))
        .arg(
            flag("related", "DIRECTION")
                .requires("online")
                .value_parser(["references", "cited-by"])
                .help(ibis_engine::catalogue::text("cli-related-help", None, &[]).unwrap_or_default()),
        )
}

pub(super) fn verify<R: BufRead>(run: Run<'_, R>) -> Result<Step, Failure> {
    let Run { args, input, .. } = run;
    let text = match args.get_one::<String>("text") {
        // A file name reads that file: a reference list kept as text.
        Some(name) if !name.contains('\n') && Path::new(name).is_file() => {
            let mut bytes = Vec::new();
            std::fs::File::open(name)
                .and_then(|file| {
                    file.take((ibis_engine::MAX_VERIFY_BYTES + 1) as u64)
                        .read_to_end(&mut bytes)
                })
                .map_err(|_| EngineError::new(ErrorCode::BadInput))?;
            String::from_utf8(bytes).map_err(|_| {
                Failure::new(
                    ErrorCode::BadInput,
                    cli("cli-verify-not-text", &[("path", &human::field(name))]),
                )
            })?
        }
        Some(text) => text.clone(),
        None => {
            let mut text = String::new();
            input
                .take((ibis_engine::MAX_VERIFY_BYTES + 1) as u64)
                .read_to_string(&mut text)
                .map_err(|_| EngineError::new(ErrorCode::BadInput))?;
            if !args.get_flag("online") {
                return Ok(Step::Ask(json!(ibis_engine::VerifyRequest::local_selection(text))));
            }
            text
        }
    };
    Ok(Step::Ask(
        json!({"text":text,"online":args.get_flag("online"),"search":args.get_flag("search"),"related":args.get_one::<String>("related")}),
    ))
}

pub(super) fn declare_reference_set(_: Method, subcommand: Command) -> Command {
    subcommand
        .arg(
            Arg::new("set")
                .value_name("FILE")
                .required(true)
                .value_parser(clap::value_parser!(PathBuf))
                .help(cli("cli-set-path", &[])),
        )
        .arg(
            Arg::new("collection")
                .long("collection")
                .value_name("LIBRARY_ID")
                .conflicts_with("bibliography")
                .help(cli("cli-set-collection", &[])),
        )
        .arg(
            Arg::new("cited")
                .long("cited")
                .value_name("KEY")
                .conflicts_with("bibliography")
                .help(cli("cli-set-cited", &[])),
        )
        .arg(
            Arg::new("confirm")
                .long("confirm")
                .value_name("TOKEN")
                .requires("review")
                .help(cli("cli-set-confirm", &[])),
        )
        .arg(
            Arg::new("mint")
                .long("mint")
                .value_name("KEY")
                .action(ArgAction::Append)
                .help("Save a reference by its current library key"),
        )
        .arg(
            Arg::new("id")
                .long("id")
                .value_name("ID_JSON")
                .action(ArgAction::Append)
                .conflicts_with("mint")
                .help("Save a reference by the item id from search --json and mint a key if needed"),
        )
        .arg(
            Arg::new("forget")
                .long("forget")
                .value_name("KEY")
                .conflicts_with("bibliography")
                .help("Remove an old key from the set"),
        )
        .arg(
            Arg::new("bibliography")
                .long("bibliography")
                .value_name("BIB_FILE")
                .value_parser(clap::value_parser!(PathBuf))
                .help("Use this project's bibliography to avoid keys in use"),
        )
        .arg(
            Arg::new("undo")
                .long("undo")
                .value_name("TOKEN")
                .conflicts_with("bibliography")
                .help(cli("cli-set-undo", &[])),
        )
        .group(clap::ArgGroup::new("review").args(["collection", "cited"]))
        .group(
            clap::ArgGroup::new("edit")
                .args(["mint", "id", "forget", "collection", "cited", "undo"])
                .required(true),
        )
}

pub(super) fn reference_set<R: BufRead>(run: Run<'_, R>) -> Result<Step, Failure> {
    let Run { args, .. } = run;
    let confirm = serde_json::from_value(json!(args.get_one::<String>("confirm")))
        .map_err(|_| EngineError::new(ErrorCode::BadInput))?;
    let edit = if let Some(key) = args.get_one::<String>("cited") {
        ibis_engine::ReferenceSetEdit::Cited {
            key: key.clone(),
            confirm,
        }
    } else if let Some(token) = args.get_one::<String>("undo") {
        ibis_engine::ReferenceSetEdit::UndoZoteroCollection {
            operation: serde_json::from_value(json!(token)).map_err(|_| EngineError::new(ErrorCode::BadInput))?,
        }
    } else if let Some(library) = args.get_one::<String>("collection") {
        ibis_engine::ReferenceSetEdit::ZoteroCollection {
            library: LibraryId::new(library).map_err(|_| EngineError::new(ErrorCode::BadInput))?,
            confirm,
        }
    } else if let Some(key) = args.get_one::<String>("forget") {
        ibis_engine::ReferenceSetEdit::Forget { key: key.clone() }
    } else {
        let items = if let Some(ids) = args.get_many::<String>("id") {
            ids.map(|id| {
                serde_json::from_str(id)
                    .map(ItemSelector::Id)
                    .map_err(|_| EngineError::new(ErrorCode::BadInput))
            })
            .collect::<Result<_, _>>()?
        } else {
            args.get_many::<String>("mint")
                .into_iter()
                .flatten()
                .cloned()
                .map(ItemSelector::Key)
                .collect()
        };
        ibis_engine::ReferenceSetEdit::Mint {
            items,
            bibliography: chosen(args, "bibliography")?,
        }
    };
    Ok(Step::Ask(json!({"path": chosen(args, "set")?, "edit": edit})))
}

pub(super) fn retraction_check<R: BufRead>(run: Run<'_, R>) -> Result<Step, Failure> {
    let Run { args, .. } = run;
    let target = if let Some(value) = args.get_one::<String>("item") {
        json!({"scope":"one", "value":value})
    } else if let Some(document) = chosen(args, "document")? {
        json!({"scope":"manuscript", "document":document})
    } else {
        json!({"scope":"library"})
    };
    let mut params = json!({"target":target});
    if run.method == Method::CheckIdentifiers {
        params["search_titles"] = json!(true);
    }
    Ok(Step::Ask(params))
}

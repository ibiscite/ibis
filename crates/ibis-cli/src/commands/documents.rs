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

pub(super) fn declare_carry(method: Method, subcommand: Command) -> Command {
    let flag = flags(method);
    let text = |id, name, help| {
        Arg::new(id)
            .value_name(name)
            .required(true)
            .value_parser(clap::value_parser!(PathBuf))
            .help(help)
    };
    subcommand
        .after_help(
            "Lines that cite something and read the same in both texts were copied. The papers they cite are\n\
             added to the .bib the document names, and a key that names another paper there is changed in the\n\
             copied lines alone. Without --confirm nothing is written.\n\n\
             Example:\n  ibis carry chapter2.md --from chapter1.md",
        )
        .arg(text(
            "document",
            "DOCUMENT",
            "The LaTeX, Markdown or Typst text the paragraph was pasted into",
        ))
        .arg(text("from", "FILE", "The text it was copied from").long("from"))
        .arg(flag("confirm", "TOKEN"))
}

pub(super) fn carry<R: BufRead>(run: Run<'_, R>) -> Result<Step, Failure> {
    let Run { args, .. } = run;
    Ok(Step::Ask(json!({
        "document": chosen(args, "document")?,
        "from": chosen(args, "from")?,
        "confirm": args.get_one::<String>("confirm"),
    })))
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
            .value_parser(Targets(ONLINE_CHECKS.into_iter().filter(|(_, method)| public_actions().any(|m| m == *method)).collect()))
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
    Ok(Step::Done(Box::new(Execution::Result(
        human::with_summary(result, matches.get_flag("json"), holdings(engine), names, out),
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

pub(super) fn declare_import_preflight(_: Method, subcommand: Command) -> Command {
    subcommand.arg(
        Arg::new("input")
            .value_name("FILE")
            .value_parser(clap::value_parser!(PathBuf))
            .required(true)
            .help("The BibTeX, RIS or EndNote XML file to check"),
    )
}

pub(super) fn import_preflight<R: BufRead>(run: Run<'_, R>) -> Result<Step, Failure> {
    let Run { args, .. } = run;
    let file = chosen(args, "input")?.ok_or_else(|| EngineError::new(ErrorCode::Usage))?;
    Ok(Step::Ask(json!({"file":file})))
}

pub(super) fn declare_authorities(_: Method, subcommand: Command) -> Command {
    subcommand
        .after_help(
            "Reads full case citations, Id., short forms such as Vale, 512 U.S. at 106, supra, U.S.C. and\n\
         C.F.R. sections, federal rules and the Constitution. Cases are listed alphabetically, then\n\
         statutes, rules, regulations and constitutional provisions, each with the lines (paragraphs\n\
         in Word) that cite it; five or more read passim. A short form Ibis cannot trace to one full\n\
         citation is listed apart and exits 1; nothing is guessed.\n\n\
         With --to, a Word brief is copied with Word's own table of authorities fields: an entry after\n\
         each traced citation, as Word's Mark Citation writes it, and the table where a paragraph\n\
         reads [table of authorities]. Update the fields in Word (select all, F9) for page numbers.\n\n\
         Examples:\n  \
         ibis authorities brief.md\n  \
         ibis authorities brief.docx --to brief-marked.docx",
        )
        .arg(
            Arg::new("document")
                .value_name("BRIEF")
                .required(true)
                .value_parser(clap::value_parser!(PathBuf))
                .help("A brief in Word, OpenDocument, Markdown, LaTeX, Typst or plain text; it is never changed"),
        )
        .arg(
            Arg::new("to")
                .long("to")
                .value_name("NEW_DOCX")
                .value_parser(clap::value_parser!(PathBuf))
                .help("Write a copy of a Word brief with Word's table of authorities fields"),
        )
}

pub(super) fn authorities<R: BufRead>(run: Run<'_, R>) -> Result<Step, Failure> {
    let Run { args, .. } = run;
    Ok(Step::Ask(json!({
        "document": chosen(args, "document")?,
        "output": destination(args, "to")?,
    })))
}

pub(super) fn declare_trials(_: Method, subcommand: Command) -> Command {
    subcommand
        .after_help(
            "Reads registration numbers with their registry's prefix: ClinicalTrials.gov (NCT), ISRCTN,\n\
         ANZCTR (ACTRN), DRKS, UMIN, jRCT, PACTR, CTRI, ChiCTR, KCT, EU CT numbers, and EudraCT\n\
         numbers where the text names EudraCT. A number whose registry has a fixed length and that\n\
         has another is named and exits 1. ICMJE asks for the number in the abstract and at the\n\
         trial's first mention.\n\n\
         Example:\n  \
         ibis trials manuscript.docx",
        )
        .arg(
            Arg::new("document")
                .value_name("MANUSCRIPT")
                .required(true)
                .value_parser(clap::value_parser!(PathBuf))
                .help("A manuscript in Word, OpenDocument, Markdown, LaTeX, Typst or plain text; it is never changed"),
        )
}

pub(super) fn trials<R: BufRead>(run: Run<'_, R>) -> Result<Step, Failure> {
    let Run { args, .. } = run;
    Ok(Step::Ask(json!({
        "document": chosen(args, "document")?,
    })))
}

pub(super) fn declare_format(_: Method, subcommand: Command) -> Command {
    subcommand
        .arg(
            Arg::new("document")
                .value_name("DOCX_OR_ODT")
                .required(true)
                .value_parser(clap::value_parser!(PathBuf))
                .help("The original document with citation markers"),
        )
        .arg(
            Arg::new("to")
                .long("to")
                .value_name("NEW_FILE")
                .required(true)
                .value_parser(clap::value_parser!(PathBuf))
                .help("A new file of the same document type"),
        )
        .arg(
            Arg::new("style")
                .long("style")
                .value_name("STYLE")
                .default_value("apa")
                .help("The CSL style to apply"),
        )
        .arg(
            Arg::new("locale")
                .long("locale")
                .value_name("LOCALE")
                .help("Override the style's output locale"),
        )
}

pub(super) fn format<R: BufRead>(run: Run<'_, R>) -> Result<Step, Failure> {
    let Run { args, .. } = run;
    Ok(Step::Ask(json!({
        "document": chosen(args, "document")?,
        "output": destination(args, "to")?,
        "style": args.get_one::<String>("style"),
        "output_locale": args.get_one::<String>("locale"),
    })))
}

pub(super) fn declare_correct_pages(_: Method, subcommand: Command) -> Command {
    subcommand
        .arg(
            Arg::new("document")
                .value_name("DOCUMENT")
                .required(true)
                .value_parser(clap::value_parser!(PathBuf))
                .help("The manuscript that cites the replaced source; it is never changed"),
        )
        .arg(
            Arg::new("apply")
                .long("apply")
                .value_name("ID")
                .action(ArgAction::Append)
                .requires("to")
                .help("Make this correction from the review; repeat it for each one you checked"),
        )
        .arg(
            Arg::new("to")
                .long("to")
                .value_name("NEW_FILE")
                .requires("apply")
                .value_parser(clap::value_parser!(PathBuf))
                .help("A new file of the same kind for the corrected copy"),
        )
        .after_help(
            "Attach the replacement as the reference's only version first. Run without --apply to review.\n\
             Only a quotation beside its citation can be matched, and only a PDF with printed page labels \
             gives a page.\n\
             Citations in text boxes, and live ones changed by hand, are only listed.\n\
             Keep the copy beside the original: its links to other files are not changed. Included files are \
             not reviewed.",
        )
}

pub(super) fn correct_pages<R: BufRead>(run: Run<'_, R>) -> Result<Step, Failure> {
    let Run { args, .. } = run;
    let mut params = json!({ "document": chosen(args, "document")? });
    if let Some(ids) = args.get_many::<String>("apply") {
        params["apply"] = json!(ids.collect::<Vec<_>>());
        params["output"] = json!(destination(args, "to")?);
    }
    Ok(Step::Ask(params))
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

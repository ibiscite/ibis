use super::*;

pub(super) fn declare_lookup(method: Method, subcommand: Command) -> Command {
    let flag = flags(method);
    subcommand
    .group(clap::ArgGroup::new("lookup-input").args(["identifier", "pdf"]).required(true))
    .arg(Arg::new("identifier").value_name("REFERENCE").help("An identifier, software (pypi:NAME, cran:NAME, npm:NAME, github:OWNER/REPO, a Zenodo record or a CITATION.cff path), public URL, legal citation, BibTeX, RIS or CSL JSON, a reference copied from a reference list, title or search phrase"))
    .arg(flag("pdf", "FILE").value_parser(clap::value_parser!(PathBuf)))
    .arg(flag("style", "STYLE"))
}

pub(super) fn lookup<R: BufRead>(run: Run<'_, R>) -> Result<Step, Failure> {
    let Run { args, .. } = run;
    let given = args.get_one::<String>("identifier").map_or("", String::as_str);
    // The person typed this path here, so it is their choice of file.
    let (identifier, cff) = if given.to_ascii_lowercase().ends_with(".cff") && !given.contains("://") {
        ("", Some(given))
    } else {
        (given, None)
    };
    Ok(Step::Ask(json!({"identifier": identifier, "cff": cff,
    "pdf": args.get_one::<PathBuf>("pdf"), "style": args.get_one::<String>("style")})))
}

pub(super) fn declare_archive_link(method: Method, subcommand: Command) -> Command {
    let flag = flags(method);
    subcommand
        .arg(
            Arg::new("url")
                .value_name("URL")
                .required(true)
                .help("The link to find or save a snapshot of"),
        )
        .arg(flag("save", ""))
}

pub(super) fn archive_link<R: BufRead>(run: Run<'_, R>) -> Result<Step, Failure> {
    let Run { args, .. } = run;
    Ok(Step::Ask(
        json!({"url": args.get_one::<String>("url"), "save": args.get_flag("save")}),
    ))
}

pub(super) fn declare_add_lookup(subcommand: Command) -> Command {
    subcommand
        .after_help("Read one CSL-JSON record from stdin.")
        .group(
            clap::ArgGroup::new("lookup-destination")
                .args(["bib", "to-zotero"])
                .required(true),
        )
        .arg(
            Arg::new("bib")
                .long("bib")
                .value_name("FILE")
                .value_parser(clap::value_parser!(PathBuf))
                .help("Add the record to this BibTeX file"),
        )
        .arg(
            Arg::new("to-zotero")
                .long("to-zotero")
                .action(ArgAction::SetTrue)
                .help("Add the record to Zotero, My Library unless --library names another"),
        )
        .arg(
            Arg::new("library")
                .long("library")
                .value_name("ID")
                .requires("to-zotero")
                .help("The Zotero library to add to, by its id in `ibis libraries`"),
        )
        .arg(
            Arg::new("pdf")
                .long("pdf")
                .value_name("FILE")
                .value_parser(clap::value_parser!(PathBuf))
                .requires("to-zotero")
                .help("Attach this local PDF to the Zotero record"),
        )
        .arg(
            Arg::new("confirm")
                .long("confirm")
                .value_name("TOKEN")
                .help("Save the exact addition from an earlier preview"),
        )
}

pub(super) fn add_lookup<R: BufRead>(run: Run<'_, R>) -> Result<Step, Failure> {
    let Run { args, input, .. } = run;
    let destination = args.get_one::<PathBuf>("bib").map_or_else(
        || json!({"kind":"zotero", "library":args.get_one::<String>("library")}),
        |path| json!({"kind":"bibtex", "path":path}),
    );
    Ok(Step::Ask(
        json!({"record":stdin_json(input)?, "destination":destination,
    "pdf":args.get_one::<PathBuf>("pdf"), "confirm":args.get_one::<String>("confirm")}),
    ))
}

pub(super) fn declare_undo_lookup(subcommand: Command) -> Command {
    subcommand.after_help("Read the undo receipt from stdin.")
}

pub(super) fn undo_lookup<R: BufRead>(run: Run<'_, R>) -> Result<Step, Failure> {
    let Run { input, .. } = run;
    Ok(Step::Ask(json!({"undo":stdin_json(input)?})))
}

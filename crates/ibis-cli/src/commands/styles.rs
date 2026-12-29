use super::*;

pub(super) fn declare_libraries(_: Method, subcommand: Command) -> Command {
    subcommand.about("List the libraries and their warnings")
}

pub(super) fn declare_styles(method: Method, subcommand: Command) -> Command {
    let flag = flags(method);
    subcommand
    .about("Find bundled CSL styles and citation languages")
    .after_help("Examples:\n  ibis styles            # the common styles first\n  ibis styles nature\n  ibis styles \"gb/t 7714\"\n  ibis styles --locales")
    .arg(
        Arg::new("query")
            .value_name("WORDS")
            .num_args(0..)
            .help("Words from a style's title or id; every word must match"),
    )
    .arg(flag("limit", "N").help("Return at most N styles, up to 20000"))
    .arg(flag("offset", "N").help("Skip the first N styles"))
    .arg(
        Arg::new("locales")
            .long("locales")
            .action(ArgAction::SetTrue)
            .help("List citation languages instead of styles"),
    )
}

pub(super) fn styles<R: BufRead>(run: Run<'_, R>) -> Result<Step, Failure> {
    let Run { args, .. } = run;
    let words: Vec<&str> = args
        .get_many::<String>("query")
        .into_iter()
        .flatten()
        .map(String::as_str)
        .collect();
    Ok(Step::Ask(json!({
        "query": (!words.is_empty()).then(|| words.join(" ")),
        "limit": args.get_one::<usize>("limit"),
        "offset": args.get_one::<usize>("offset"),
    })))
}

pub(super) fn declare_outputs(_: Method, subcommand: Command) -> Command {
    subcommand
        .about("List the outputs cite writes: key syntaxes, templates and common styles")
        .after_help("Each id is what --format takes. Any other bundled style: ibis styles")
}

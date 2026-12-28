use super::*;

pub(super) fn declare_show(method: Method, subcommand: Command) -> Command {
    let command = subcommand.args(reference_args());
    if method == Method::Show {
        command.about("Show one reference").arg(
            Arg::new("at")
                .long("at")
                .value_name("TIME")
                .help("Print the recording link at one timestamp (12:34 or 1:02:03)"),
        )
    } else {
        command
            .about("Print a link to a reference or PDF in Zotero")
            .arg(
                Arg::new("pdf")
                    .long("pdf")
                    .action(ArgAction::SetTrue)
                    .help("Link to the reference's PDF"),
            )
            .arg(
                Arg::new("attachment")
                    .long("attachment")
                    .value_name("KEY")
                    .requires("pdf")
                    .help("Choose the PDF by its Zotero attachment key"),
            )
            .arg(
                Arg::new("page")
                    .long("page")
                    .value_name("N")
                    .requires("pdf")
                    .value_parser(clap::value_parser!(u32).range(1..))
                    .help("Open at the file's own page, counting from 1"),
            )
    }
}

pub(super) fn show<R: BufRead>(run: Run<'_, R>) -> Result<Step, Failure> {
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
    if method == Method::ZoteroLink {
        params["target"] = if args.get_flag("pdf") {
            json!({"kind":"pdf","page":args.get_one::<u32>("page"),"attachment":args.get_one::<String>("attachment")})
        } else {
            json!({"kind":"reveal"})
        };
    }
    let mut result = dispatch(engine, method, &params, cancel).map_err(|error| match &key {
        _ if matches!(
            error.reason,
            Some(
                ErrorReason::ZoteroReferenceNeeded | ErrorReason::ZoteroPdfMissing | ErrorReason::ZoteroPdfChoiceNeeded
            )
        ) =>
        {
            Failure::from(error)
        }
        Some(key) => key_failure(engine, matches, key, error, libraries_open(engine)),
        None if error.code == ErrorCode::NotFound => Failure::explained(error, cli("cli-id-not-found", &[])),
        None if error.code == ErrorCode::BadInput => Failure::explained(error, cli("cli-id-help", &[])),
        None => Failure::from(error),
    })?;
    if let Response::Engine(Reply::Show(shown)) = &result.data
        && let Some(time) = args.get_one::<String>("at")
    {
        let uri = shown
            .value
            .item
            .object
            .as_record()
            .and_then(|record| ibis_core::identifier::recording_link(record, &ibis_core::locator::read_time(time)?))
            .ok_or_else(|| Failure::explained(EngineError::new(ErrorCode::BadInput), cli("cli-recording-time", &[])))?;
        result.data = Response::Local(json!({"uri":uri}));
        result.text = Some(uri);
    }
    Ok(Step::Done(Box::new(Execution::Result(
        human::with_summary(result, matches.get_flag("json"), holdings(engine), names, out),
        None,
    ))))
}

use super::*;
use ibis_core::identifier::{pdf_page_link, shared_recording_link, text_link};
use std::num::NonZeroU32;

pub(super) fn declare_show(method: Method, subcommand: Command) -> Command {
    let command = subcommand.args(reference_args());
    if method == Method::Show {
        command
            .about("Show one reference")
            .after_help("Examples:\n  ibis show vale2024lanterns\n  ibis show vale2024lanterns --page 12")
            .group(clap::ArgGroup::new("location").args(["at", "text", "page", "question"]))
            .arg(
                Arg::new("at")
                    .long("at")
                    .value_name("TIME")
                    .help("Print the recording link at one timestamp (12:34 or 1:02:03)"),
            )
            .arg(
                Arg::new("text")
                    .long("text")
                    .value_name("WORDS")
                    .help("Print a web page link containing these exact words from the page"),
            )
            .arg(
                Arg::new("page")
                    .long("page")
                    .value_name("N")
                    .value_parser(clap::value_parser!(NonZeroU32))
                    .help("Print a direct PDF link at the file’s own page, counting from 1"),
            )
            .arg(
                Arg::new("question")
                    .long("question")
                    .action(ArgAction::SetTrue)
                    .help("Print a question with shareable citation details for this work"),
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
        Some(id) => {
            let value = explain(parse_json(id.as_bytes()), |error| {
                json_help(error, || cli("cli-id-help", &[]))
            })?;
            (json!({"item":{"by":"id","value":value}}), None)
        }
        None => {
            let key = args.get_one::<String>("key").cloned().unwrap_or_default();
            (json!({"item":{"by":"key","value":key}}), Some(key))
        }
    };
    if method == Method::Highlights {
        params["style"] = json!(args.get_one::<String>("style"));
        params["from"] = json!(args.get_one::<u32>("from"));
    }
    if method == Method::ZoteroLink {
        params["target"] = if args.get_flag("pdf") {
            json!({"kind":"pdf","page":args.get_one::<u32>("page"),"attachment":args.get_one::<String>("attachment")})
        } else {
            json!({"kind":"reveal"})
        };
    }
    let mut result = dispatch(engine, method, &params, cancel).map_err(|error| match &key {
        _ if matches!(method, Method::Show | Method::ZoteroLink)
            && matches!(
                error.reason,
                Some(
                    ErrorReason::ZoteroReferenceNeeded
                        | ErrorReason::ZoteroPdfMissing
                        | ErrorReason::ZoteroPdfChoiceNeeded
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
        && args.get_flag("question")
    {
        let question = shown
            .value
            .item
            .object
            .as_record()
            .and_then(|record| ibis_engine::picker::question(record, ibis_engine::catalogue::language()))
            .ok_or_else(|| {
                Failure::explained(
                    EngineError::new(ErrorCode::BadInput),
                    cli("cli-question-unavailable", &[]),
                )
            })?;
        result.data = Response::Local(json!({"question":question}));
        result.text = Some(question);
    } else if let Response::Engine(Reply::Show(shown)) = &result.data
        && args.contains_id("location")
    {
        let record = shown.value.item.object.as_record();
        let (uri, why) = if let Some(time) = args.get_one::<String>("at") {
            (
                record.and_then(|r| shared_recording_link(r, &ibis_core::locator::read_time(time)?)),
                "cli-recording-time",
            )
        } else if let Some(words) = args.get_one::<String>("text") {
            (record.and_then(|r| text_link(r, words)), "cli-location-text")
        } else {
            (
                record.and_then(|r| pdf_page_link(r, *args.get_one::<NonZeroU32>("page")?)),
                "cli-location-page",
            )
        };
        let uri = uri.ok_or_else(|| Failure::explained(EngineError::new(ErrorCode::BadInput), cli(why, &[])))?;
        result.data = Response::Local(json!({"uri":uri}));
        result.text = Some(uri);
    }
    let result = human::with_summary(result, matches.get_flag("json"), holdings(engine), names, out);
    let repeated = engine.repeated(key.into_iter().collect(), None);
    Ok(Step::Done(Box::new(if repeated.is_empty() {
        Execution::Result(result, None)
    } else {
        Execution::Noted(result, repeated)
    })))
}

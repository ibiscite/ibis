use super::*;

pub(super) fn declare_schema(_: Method, subcommand: Command) -> Command {
    subcommand.about("Print the JSON Schema of each method").arg(
        Arg::new("method")
            .value_name("METHOD")
            .value_parser(Targets::named(cli_methods()))
            .help("Print only this method's schema; leave out for every method"),
    )
}

pub(super) fn schema<R: BufRead>(run: Run<'_, R>) -> Result<Step, Failure> {
    let Run { args, .. } = run;
    Ok(Step::Ask(json!({"method":args.get_one::<Method>("method")})))
}

pub(super) fn declare_call(_: Method, subcommand: Command) -> Command {
    subcommand
        .about("Call a method with JSON parameters")
        .after_help("Example:\n  ibis call search --params '{\"query\":\"garcia\",\"limit\":5}' --file refs.bib --json")
        .arg(
            Arg::new("method")
                .value_name("METHOD")
                .required(true)
                .value_parser(Targets::named(public_actions()))
                .help("The public action to run, as listed by ibis doctor --json"),
        )
        .arg(
            Arg::new("params")
                .long("params")
                .value_name("JSON")
                .conflicts_with("stdin")
                .help("The method's parameters as one JSON object"),
        )
        .arg(
            Arg::new("stdin")
                .long("stdin")
                .action(ArgAction::SetTrue)
                .help("Read method parameters from stdin"),
        )
}

pub(super) fn call<R: BufRead>(run: Run<'_, R>) -> Result<Step, Failure> {
    let Run {
        engine,
        matches,
        args,
        input,
        cancel,
        method,
        ..
    } = run;
    let called = *args
        .get_one::<Method>("method")
        .ok_or(EngineError::new(ErrorCode::Usage))?;
    let params_help = || cli("cli-params-help", &[("method", called.as_str())]);
    let params = if args.get_flag("stdin") {
        explain(stdin_json(input), |_| params_help())?
    } else {
        args.get_one::<String>("params")
            .map(|params| explain(parse_json(params.as_bytes()), |_| params_help()))
            .transpose()?
            .unwrap_or(Value::Null)
    };
    let result = dispatch(engine, method, &json!({"method":called,"params":params}), cancel).map_err(|error| {
        if matches!(called, Method::Show | Method::Entry)
            && params.pointer("/item/by") == Some(&json!("key"))
            && let Some(key) = params.pointer("/item/value").and_then(Value::as_str)
        {
            return key_failure(engine, matches, key, error, libraries_open(engine));
        }
        if error.reason.is_some() || error.citation_error.is_some() || error.refusal.is_some() {
            Failure::from(error)
        } else {
            Failure::explained(
                error,
                if error.code == ErrorCode::BadInput {
                    params_help()
                } else {
                    human::code_sentence(error.code)
                },
            )
        }
    })?;
    let citing = if called == Method::Cite {
        serde_json::from_value::<CitationRequest>(params)
            .ok()
            .as_ref()
            .map(request_citing)
    } else {
        None
    };
    Ok(Step::Done(Box::new(Execution::Result(result, citing))))
}

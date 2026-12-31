use super::*;

pub(super) fn declare_cite(_: Method, subcommand: Command) -> Command {
    subcommand
    .about("Write a citation")
    .after_help(
        "Options after a key apply to that key, as in the picker:\n  \
         ibis cite vale2024lanterns --locator \"p. 12\" --prefix see fen2023clouds --omit-author\n\n\
         Examples:\n  \
         ibis cite vale2024lanterns\n  \
         ibis cite vale2024lanterns --file refs.bib --format autocite\n  \
         ibis cite vale2024lanterns --file refs.bib --style apa --bibliography\n  \
         ibis cite vale2024lanterns --file refs.bib --for-app com.microsoft.Word\n  \
         ibis schema cite   # the CitationRequest that --request reads",
    )
    .arg(
        Arg::new("keys")
            .value_name("KEY")
            .help("Citation keys, in the order they appear in the citation")
            .num_args(1..)
            .required_unless_present_any(["request", "records", "keys-from"])
            .conflicts_with_all(["request", "records", "keys-from"]),
    )
    .arg(
        Arg::new("keys-from").long("keys-from").value_name("FILE")
            .value_parser(clap::value_parser!(PathBuf))
            .conflicts_with_all(["keys", "request", "records", "locator", "prefix", "suffix", "omit-author"])
            .help("Read one citation key per line from FILE, or - for stdin, each with the page after a tab if there is one; ignore blanks and # comments"),
    )
    .arg(
        Arg::new("request")
            .long("request")
            .action(ArgAction::SetTrue)
            .conflicts_with_all([
                "keys",
                "format",
                "style",
                "writing",
                "form",
                "locale",
                "bibliography",
                "locator",
                "prefix",
                "suffix",
                "omit-author",
                "keep-order",
            ])
            .help("Read the whole request from stdin as JSON; see: ibis schema cite"),
    )
    .arg(
        Arg::new("records")
            .long("records")
            .action(ArgAction::SetTrue)
            .conflicts_with_all([
                "request",
                "writing",
                "document",
                "for-app",
                "locator",
                "prefix",
                "suffix",
                "omit-author",
                "keep-order",
            ])
            .help("Cite every CSL-JSON record in the array on stdin, with no library; see: ibis schema records"),
    )
    .arg(
        Arg::new("format")
            .long("format")
            .value_name("FORMAT")
            .help_heading(OUTPUT)
            .help(format!(
                "Output to write: a key syntax, a template or a common style [default: {}]; list them with: ibis outputs",
                ibis_engine::outputs::DEFAULT_STYLE
            ))
            .hide_possible_values(true)
            .conflicts_with("style")
            .value_parser(output_ids()),
    )
    .args(bib_dialect_args().map(|arg| arg.help_heading(OUTPUT)))
    .arg(
        Arg::new("style")
            .long("style")
            .value_name("STYLE_ID")
            .help_heading(OUTPUT)
            .help("Format with any CSL style instead; list them with: ibis styles"),
    )
    .arg(
        Arg::new("writing").long("project").value_name("NAME")
            .help_heading(OUTPUT)
            .conflicts_with_all(["format", "style", "for-app", "request"])
            .help("Use this project's output and bibliography; list names with: ibis projects list"),
    )
    .group(clap::ArgGroup::new("from-app-settings").args(["writing", "for-app", "document"]).multiple(false))
    .arg(Arg::new("document").long("document").value_name("PATH")
        .value_parser(clap::value_parser!(PathBuf))
        .conflicts_with_all(["writing", "request", "for-app"])
        .help("Use an explicit document's bibliography/csl front matter to select a project"))
    .arg(Arg::new("strict").long("strict").action(ArgAction::SetTrue)
        .help(ibis_engine::catalogue::text("cli-strict-help", None, &[]).unwrap_or_default()))
    .arg(
        Arg::new("for-app")
            .long("for-app")
            .value_name("APP_ID")
            .value_parser(clap::builder::NonEmptyStringValueParser::new())
            .help_heading(OUTPUT)
            .help("Use the format Ibis uses for this app from its settings, a macOS bundle ID or Windows executable; --style or --format stands in for your usual format"),
    )
    .arg(
        Arg::new("bibliography")
            .long("bibliography")
            .action(ArgAction::SetTrue)
            .conflicts_with("form")
            .help_heading(OUTPUT)
            .help("Format bibliography entries, in --style or a style --format names"),
    )
    .arg(Arg::new("form").long("form").value_name("FORM").help_heading(OUTPUT).help("Citation form [default: normal]").value_parser([
        "normal",
        "narrative",
        "author-only",
        "year-only",
        "full",
        "bibliography-only",
    ]))
    .arg(
        Arg::new("keep-order")
            .long("keep-order")
            .action(ArgAction::SetTrue)
            .help_heading(OUTPUT)
            .help("Keep the keys in the order given where a style would sort them"),
    )
    .arg(
        Arg::new("locale")
            .long("locale")
            .value_name("LOCALE")
            .help_heading(OUTPUT)
            .help("Language for --style output, such as de-DE; default the style's own. List them with: ibis styles --locales"),
    )
    .arg(
        Arg::new("locator")
            .long("locator")
            .help_heading(PER_KEY)
            .value_name("LOCATOR")
            .action(ArgAction::Append)
            .help("Pinpoint the key before it, such as \"p. 12\", \"12-14\" or \"section 7.1.5\""),
    )
    .arg(
        Arg::new("prefix")
            .long("prefix")
            .help_heading(PER_KEY)
            .value_name("TEXT")
            .action(ArgAction::Append)
            .help("Text before the key before it, such as \"see\""),
    )
    .arg(
        Arg::new("suffix")
            .long("suffix")
            .help_heading(PER_KEY)
            .value_name("TEXT")
            .action(ArgAction::Append)
            .help("Text after the key before it"),
    )
    .arg(
        Arg::new("omit-author")
            .long("omit-author")
            .help_heading(PER_KEY)
            // Append keeps every occurrence's index; Count keeps only the last.
            .num_args(0)
            .default_missing_value("true")
            .action(ArgAction::Append)
            .help("Leave out the author of the key before it"),
    )
}

fn cite_request<R: BufRead>(run: Run<'_, R>) -> Result<Step, Failure> {
    let Run {
        engine,
        args,
        input,
        cancel,
        method,
        ..
    } = run;
    let request_help = cli("cli-request-help", &[]);
    let mut params = explain(stdin_json(input), |_| request_help.clone())?;
    let context = writings::chosen(args)?;
    let destination = context.destination(args, None)?;
    let fields = params
        .as_object_mut()
        .ok_or_else(|| Failure::new(ErrorCode::BadInput, &request_help))?;
    if let Some(destination) = &destination
        && fields.insert("output".into(), json!(destination.output)).is_some()
    {
        return Err(Failure::new(ErrorCode::Usage, cli("cli-request-app-output", &[])));
    }
    if args.get_flag("strict") {
        fields.insert("strict".into(), json!(true));
    }
    let request: CitationRequest =
        serde_json::from_value(params.clone()).map_err(|_| Failure::new(ErrorCode::BadInput, &request_help))?;
    let citing = request_citing(&request);
    let result = if let Some(writing) = &context.writing {
        let answer = engine.cite_writing(&request, writing, cancel)?;
        finish_citation(
            headless::Citation::Project(Box::new(answer)),
            destination,
            request.items.len(),
            &request.output,
        )?
    } else {
        let mut result = explain(dispatch(engine, method, &params, cancel), |error| {
            if error.code == ErrorCode::BadInput {
                request_help.clone()
            } else {
                human::code_sentence(error.code)
            }
        })?;
        if let Response::Engine(Reply::Citation(citation)) = &mut result.data {
            citation.value.destination = destination;
        }
        result
    };
    Ok(Step::Done(Box::new(Execution::Result(result, Some(citing)))))
}

fn cite_records<R: BufRead>(run: Run<'_, R>) -> Result<Step, Failure> {
    let Run {
        engine,
        args,
        input,
        cancel,
        ..
    } = run;
    let records_help = cli("cli-records-help", &[]);
    let records = explain(stdin_records(input), |error| match error.code {
        ErrorCode::ResourceLimit => cli("cli-records-too-large", &[]),
        _ => records_help.clone(),
    })?;
    let Value::Array(list) = &records else {
        return Err(Failure::new(ErrorCode::BadInput, &records_help));
    };
    let output = chosen_output(args)?;
    let form = chosen_form(args, &output)?;
    let params = json!({
        "records": records,
        "strict": args.get_flag("strict"),
        "output": output,
        "form": form,
        "output_locale": args.get_one::<String>("locale"),
    });
    let result = dispatch(engine, Method::Records, &params, cancel).map_err(|error| records_failure(error, list))?;
    let citing = human::Citing {
        labels: list
            .iter()
            .map(|record| match &record["id"] {
                Value::String(id) => id.clone(),
                id => id.to_string(),
            })
            .collect(),
        flags: vec![],
        output: output_name(&output),
        form,
        repeated: vec![],
    };
    Ok(Step::Done(Box::new(Execution::Result(result, Some(citing)))))
}

pub(super) fn cite<R: BufRead>(run: Run<'_, R>) -> Result<Step, Failure> {
    if run.args.get_flag("request") {
        return cite_request(run);
    }
    if run.args.get_flag("records") {
        return cite_records(run);
    }
    let Run {
        engine,
        matches,
        args,
        input,
        cancel,
        ..
    } = run;
    let context = writings::chosen(args)?;
    let writing = context.writing.as_ref();
    let output = if let Some(writing) = writing {
        ibis_engine::outputs::resolve(&writing.format)?
    } else {
        chosen_output(args)?
    };
    let form = chosen_form(args, &output)?;
    let named = (args.contains_id("style") || args.contains_id("format")).then_some(&output);
    let destination = context.destination(args, named)?;
    let output = destination
        .as_ref()
        .map_or(output, |destination| destination.output.clone());
    let keys = match args.get_one::<PathBuf>("keys-from") {
        Some(path) if path == Path::new("-") => keys::read(input)?,
        Some(path) => keys::file(path)?,
        None => key_items(args)?,
    };
    let mut citing = human::Citing {
        labels: keys.iter().map(|item| item.key.clone()).collect(),
        flags: keys
            .iter()
            .map(|item| {
                [
                    (item.locator.is_some(), "--locator"),
                    (!item.prefix.is_empty(), "--prefix"),
                    (!item.suffix.is_empty(), "--suffix"),
                    (item.suppress_author, "--omit-author"),
                ]
                .into_iter()
                .filter_map(|(given, flag)| given.then_some(flag))
                .collect()
            })
            .collect(),
        output: output_name(&output),
        form,
        repeated: vec![],
    };
    let request = KeyCitationRequest {
        keys: keys.clone(),
        output: output.clone(),
        form,
        strict: args.get_flag("strict"),
        output_locale: args.get_one::<String>("locale").cloned(),
        keep_order: args.get_flag("keep-order"),
    };
    let answer = engine
        .cite_keys(&request, writing, cancel)
        .map_err(|error| match error.reason {
            Some(ErrorReason::UnknownStyle) if writing.is_none() => {
                Failure::explained(error, unknown_style(&output_name(&output)))
            }
            Some(ErrorReason::UnknownLocale) if writing.is_none() => Failure::explained(
                error,
                cli(
                    "cli-locale-unknown",
                    &[(
                        "locale",
                        &human::field(args.get_one::<String>("locale").map_or("", String::as_str)),
                    )],
                ),
            ),
            _ => failed_citation_key(engine, matches, &keys, error),
        })?;
    let result = finish_citation(answer, destination, keys.len(), &output)?;
    citing.repeated = engine.repeated(citing.labels.clone(), None);
    Ok(Step::Done(Box::new(Execution::Result(result, Some(citing)))))
}

/// What a canonical CitationRequest asked for, so its findings read as sentences.
pub(crate) fn request_citing(request: &CitationRequest) -> human::Citing {
    human::Citing {
        labels: vec![],
        flags: vec![],
        output: output_name(&request.output),
        form: request.form,
        repeated: vec![],
    }
}

pub(crate) fn finish_citation(
    answer: headless::Citation,
    destination: Option<ibis_core::destination::Destination>,
    count: usize,
    output: &OutputSpec,
) -> Result<DispatchResult, Failure> {
    let (mut result, writing_result) = match answer {
        headless::Citation::Project(mut writing) => {
            writing.citation.destination = destination.clone();
            (
                ibis_engine::health::Checked {
                    value: writing.citation.clone(),
                    source_health: writing.source_health.clone(),
                },
                Some(*writing),
            )
        }
        headless::Citation::Plain(result) => (*result, None),
    };
    result.value.destination = destination;
    let result = ibis_engine::DispatchResult::citation(result, count, output)?
        .map_data(|result| Response::Engine(Reply::Citation(Box::new(result))));
    writings::with_check(result, writing_result)
}

/// The output `--style` or `--format` names, or the default.
pub(crate) fn chosen_output(args: &ArgMatches) -> Result<OutputSpec, Failure> {
    let output = match (args.get_one::<String>("style"), args.get_one::<String>("format")) {
        (Some(style), _) => OutputSpec::Csl { style: style.clone() },
        (None, format) => {
            ibis_engine::outputs::find(format.map_or(ibis_engine::outputs::DEFAULT_STYLE, String::as_str))
                .map(|output| output.output.clone())
                .ok_or_else(|| EngineError::new(ErrorCode::Internal))?
        }
    };
    // `--bibtex` or `--biblatex` names the dialect of BibTeX output.
    Ok(match (&output, bib_dialect(args)) {
        (OutputSpec::Key { syntax, .. }, Some(dialect)) if syntax == "bibtex" => OutputSpec::Key {
            syntax: syntax.clone(),
            command: Some(dialect.into()),
        },
        _ => output,
    })
}

/// The form `--form` or `--bibliography` asks for; a bibliography needs a style.
pub(crate) fn chosen_form(args: &ArgMatches, output: &OutputSpec) -> Result<CitationForm, Failure> {
    if args.get_flag("bibliography") {
        if !matches!(output, OutputSpec::Csl { .. }) {
            return Err(Failure::new(ErrorCode::Usage, cli("cli-bibliography-needs-style", &[])));
        }
        return Ok(CitationForm::BibliographyOnly);
    }
    serde_json::from_value(json!(
        args.get_one::<String>("form").map(String::as_str).unwrap_or("normal")
    ))
    .map_err(|_| Failure::from(EngineError::new(ErrorCode::Usage)))
}

/// Why records on stdin were refused, naming the first record at fault.
pub(crate) fn records_failure(error: EngineError, records: &[Value]) -> Failure {
    let mut sentence = ibis_engine::catalogue::error(&error, ibis_engine::catalogue::Audience::Cli);
    if error.reason == Some(ErrorReason::RejectedRecord)
        // Only a record-level problem drops a record; a field warning leaves it in.
        && let Some(warning) = Engine::record_problems(records).into_iter().find(|warning| {
            warning.line.is_some()
                && matches!(
                    warning.code,
                    ibis_engine::WarningCode::Syntax | ibis_engine::WarningCode::WorkLimit
                )
        })
    {
        let why = ibis_engine::catalogue::cause(&warning).unwrap_or_default();
        sentence = format!("{sentence}\nrecord {}: {why}", warning.line.unwrap_or_default());
    }
    Failure::explained(error, sentence)
}

/// An output's one name from the engine's list; a style outside it is named by its id.
pub(crate) fn output_name(output: &OutputSpec) -> String {
    match (ibis_engine::outputs::named(output), output) {
        (Some(entry), _) => entry.name.clone(),
        (None, OutputSpec::Csl { style }) => style.clone(),
        (None, OutputSpec::Preset { name } | OutputSpec::Template { name }) => name.clone(),
        (None, OutputSpec::Key { syntax, .. }) => serde_json::to_value(syntax)
            .ok()
            .and_then(|syntax| syntax.as_str().map(str::to_owned))
            .unwrap_or_default(),
    }
}

/// `--format` takes exactly the engine's output ids, each shown by its name.
pub(crate) fn output_ids() -> clap::builder::PossibleValuesParser {
    clap::builder::PossibleValuesParser::new(
        ibis_engine::outputs::choices()
            .into_iter()
            .map(|(id, name)| clap::builder::PossibleValue::new(id).help(name)),
    )
}

/// Keys with the options that follow each one, the way the picker attaches them.
pub(crate) fn key_items(args: &ArgMatches) -> Result<Vec<KeyItem>, Failure> {
    let mut items: Vec<(usize, KeyItem)> = args
        .get_many::<String>("keys")
        .into_iter()
        .flatten()
        .zip(args.indices_of("keys").into_iter().flatten())
        .map(|(key, index)| (index, KeyItem::from(key.as_str())))
        .collect();
    let owner = |flag: &str, index: usize| {
        items
            .iter()
            .rposition(|(start, _)| *start < index)
            .ok_or_else(|| Failure::new(ErrorCode::Usage, cli("cli-key-option-owner", &[("flag", flag)])))
    };
    let mut options: Vec<(usize, &str, Option<&String>)> = vec![];
    for flag in ["locator", "prefix", "suffix"] {
        let values = args.get_many::<String>(flag).into_iter().flatten();
        let indices = args.indices_of(flag).into_iter().flatten();
        options.extend(indices.zip(values).map(|(index, value)| (index, flag, Some(value))));
    }
    options.extend(
        args.indices_of("omit-author")
            .into_iter()
            .flatten()
            .map(|index| (index, "omit-author", None)),
    );
    let mut resolved = vec![];
    for (index, flag, value) in options {
        resolved.push((owner(flag, index)?, flag, value));
    }
    for (position, flag, value) in resolved {
        let item = &mut items[position].1;
        let text = || plain(value.map_or("", String::as_str));
        let repeated = match flag {
            "locator" => item
                .locator
                .replace(locator(value.map_or("", String::as_str))?)
                .is_some(),
            "prefix" => !std::mem::replace(&mut item.prefix, text()).is_empty(),
            "suffix" => !std::mem::replace(&mut item.suffix, text()).is_empty(),
            _ => std::mem::replace(&mut item.suppress_author, true),
        };
        if repeated {
            return Err(Failure::new(
                ErrorCode::Usage,
                cli(
                    "cli-key-option-repeated",
                    &[("flag", flag), ("key", &human::field(&item.key))],
                ),
            ));
        }
    }
    Ok(items.into_iter().map(|(_, item)| item).collect())
}

/// The canonical locator reader, applied to the whole value.
/// Words before or after a citation, without styling.
pub(crate) fn plain(text: &str) -> RichText {
    vec![TextRun {
        text: text.to_owned(),
        ..TextRun::default()
    }]
}

pub(crate) fn locator(text: &str) -> Result<Locator, Failure> {
    ibis_core::locator::read_alone(text)
        .or_else(|| ibis_core::locator::read_time(text))
        .ok_or_else(|| {
            Failure::new(
                ErrorCode::Usage,
                cli("cli-locator-unreadable", &[("locator", &human::field(text))]),
            )
        })
}

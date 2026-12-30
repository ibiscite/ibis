//! Every ability as a command. Its declaration says what it takes; nothing here
//! knows which ability it is.
use super::*;
use ibis_core::contract::ability::AbilityAnswer;
use ibis_engine::abilities::{Ability, Online, Takes};

pub(crate) fn declare(ability: &'static Ability) -> Command {
    let mut command = Command::new(ability.id).about(ability.docs.trim_end_matches('.'));
    if let Some(help) = ability.after_help {
        command = command.after_help(help);
    }
    if ability.takes.contains(&Takes::Project) {
        command = command.arg(
            Arg::new("project")
                .value_name("PROJECT")
                .required(true)
                .help("A project saved in Ibis, or its .bib file"),
        );
    }
    if ability.takes.contains(&Takes::Works) {
        command = command
            .arg(
                Arg::new("keys")
                    .value_name("KEY")
                    .required(true)
                    .num_args(1..)
                    .help("Citation keys from the open libraries"),
            )
            .arg(
                Arg::new("yes")
                    .long("yes")
                    .action(ArgAction::SetTrue)
                    .help("Make the change without asking"),
            );
    }
    if let Some(sends) = ability.sends() {
        command = command.args(share::send_options(sends));
    }
    if let Some(lookup) = &ability.lookup {
        command = command
            .arg(Arg::new("url").value_name("URL").required(true).help(lookup.url_help))
            .arg(
                Arg::new("save")
                    .long("save")
                    .action(ArgAction::SetTrue)
                    .help(lookup.save_help),
            );
    }
    if ability.takes.contains(&Takes::Document) {
        command = command.arg(
            Arg::new("document")
                .value_name("DOCUMENT")
                .required(true)
                .value_parser(clap::value_parser!(PathBuf))
                .help("A document in Word, OpenDocument, Markdown, LaTeX, Typst or plain text; it is never changed"),
        );
    }
    let asks = ability.asks.iter().map(|asked| {
        let option = Arg::new(asked.name)
            .long(asked.name)
            .value_name(asked.value)
            .required(asked.required)
            .help(asked.help);
        if asked.control == ibis_core::contract::home::RecordControl::Date {
            option.value_parser(|text: &str| {
                ibis_engine::abilities::past_date(text)
                    .map(|date| date.to_string())
                    .ok_or("give a date that has passed, like 2026-01-31")
            })
        } else {
            option
        }
    });
    command.args(asks)
}

pub(super) fn run<R: BufRead>(run: Run<'_, R>) -> Result<Step, Failure> {
    let ability = ibis_engine::abilities::find(run.command).ok_or(EngineError::new(ErrorCode::Usage))?;
    if ability.sends().is_some() {
        return share::send(run);
    }
    let json = run.matches.get_flag("json");
    let mut params = json!({"id": ability.id});
    if ability.takes.contains(&Takes::Project)
        && let Some(name) = run.args.get_one::<String>("project")
    {
        let file = Path::new(name)
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("bib"));
        params["project"] = if file {
            json!(real(Path::new(name))?)
        } else {
            json!(name)
        };
    }
    if ability.takes.contains(&Takes::Document) {
        params["document"] = json!(chosen(run.args, "document")?);
    }
    if ability.takes.contains(&Takes::Link) {
        params["url"] = json!(run.args.get_one::<String>("url"));
        params["publish"] = json!(run.args.get_flag("save"));
    }
    for asked in ability.asks {
        if let Some(value) = run.args.get_one::<String>(asked.name) {
            params["answers"][asked.name] = json!(value);
        }
    }
    // Said before it goes, and never among a program's lines.
    if !json && ability.sends().is_none() && matches!(ability.online, Online::Asks(_)) {
        eprintln!("{}", cli(&format!("{}-sends", ability.id), &[]));
    }
    if !ability.takes.contains(&Takes::Works) {
        return Ok(Step::Ask(params));
    }
    let keys = run.args.get_many::<String>("keys").into_iter().flatten();
    params["items"] = keys
        .map(|key| json!(ibis_engine::request::ItemSelector::Key(key.clone())))
        .collect();
    let mut result = dispatch(run.engine, run.method, &params, run.cancel)?;
    if let Response::Engine(Reply::Ability(answer)) = &result.data
        && let AbilityAnswer::Change(change) = &answer.value
        && let Some(yes) = &change.yes
    {
        let asked = !json && !run.args.get_flag("yes") && run.mode.stdin_terminal() && run.mode.stderr_terminal();
        params["yes"] = json!(yes);
        if asked {
            println!("{}", human::change(change, run.out));
        }
        if run.args.get_flag("yes") || asked && online::agreed(run.input, &cli("cli-change-ask", &[])) {
            result = dispatch(run.engine, run.method, &params, run.cancel)?;
        } else if asked {
            result.text = Some(cli("cli-change-not-made", &[]));
            return Ok(Step::Done(Box::new(Execution::Result(result, None))));
        }
    }
    Ok(Step::Done(Box::new(Execution::Result(
        human::with_summary(result, json, holdings(run.engine), run.names, run.out),
        None,
    ))))
}

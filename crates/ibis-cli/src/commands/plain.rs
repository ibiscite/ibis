//! Ordinary options and the request fields they fill, from one method row.
use super::*;

pub(super) enum Kind {
    File,
    Output,
    Text,
    List,
}
pub(super) struct OptionSpec {
    pub field: &'static str,
    pub name: &'static str,
    pub value: &'static str,
    pub kind: Kind,
    pub long: bool,
    pub help: &'static str,
    pub default: Option<&'static str>,
    pub needs: Option<&'static str>,
}

pub(super) fn declare(
    method: Method,
    mut cmd: Command,
    after: Option<&'static str>,
    options: &[OptionSpec],
) -> Command {
    if let Some(help) = after {
        cmd = cmd.after_help(help)
    }
    let schema = method.params_schema();
    for opt in options {
        let field = &schema["properties"][opt.field];
        let required = schema["required"]
            .as_array()
            .is_some_and(|items| items.iter().any(|item| item == opt.field));
        let help = if opt.help.is_empty() {
            let text = field["description"].as_str().unwrap_or_default();
            if opt.long { text } else { text.trim_end_matches('.') }
        } else {
            opt.help
        };
        let mut arg = Arg::new(opt.name)
            .value_name(opt.value)
            .required(required && opt.default.is_none())
            .help(help.replace('\n', " "));
        if opt.long {
            arg = arg.long(opt.name);
        }
        if let Some(default) = opt.default {
            arg = arg.default_value(default);
        }
        if let Some(needs) = opt.needs {
            arg = arg.requires(needs);
        }
        cmd = cmd.arg(match opt.kind {
            Kind::File | Kind::Output => arg.value_parser(clap::value_parser!(PathBuf)),
            Kind::List => arg.action(ArgAction::Append),
            Kind::Text => arg,
        });
    }
    cmd
}

pub(super) fn take(args: &ArgMatches, options: &[OptionSpec]) -> Result<Step, Failure> {
    let mut params = json!({});
    for opt in options {
        if !args.contains_id(opt.name) {
            continue;
        }
        params[opt.field] = match opt.kind {
            Kind::File => json!(chosen(args, opt.name)?),
            Kind::Output => json!(destination(args, opt.name)?),
            Kind::Text => json!(args.get_one::<String>(opt.name)),
            Kind::List => json!(
                args.get_many::<String>(opt.name)
                    .into_iter()
                    .flatten()
                    .collect::<Vec<_>>()
            ),
        };
    }
    Ok(Step::Ask(params))
}

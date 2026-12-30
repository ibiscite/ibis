//! The engine methods as commands. Each file holds a command's arguments beside
//! the request they make, so changing a command touches one place.
use super::*;

pub(super) mod abilities;
pub(super) mod bib;
pub(super) mod cite;
pub(super) mod developer;
pub(super) mod documents;
pub(super) mod online;
pub(super) mod reading;
pub(super) mod search;
pub(super) mod share;
pub(super) mod show;
pub(super) mod styles;
#[cfg(test)]
mod windows;

/// The file a person typed for `name`, where it really is.
pub(super) fn chosen(args: &ArgMatches, name: &str) -> Result<Option<PathBuf>, EngineError> {
    args.get_one::<PathBuf>(name).map(|path| real(path)).transpose()
}

pub(super) fn real(path: &Path) -> Result<PathBuf, EngineError> {
    let path = std::path::absolute(path).map_err(|_| EngineError::new(ErrorCode::BadInput))?;
    ibis_engine::chosen::file(&path).map(PathBuf::from)
}

/// The new file a person typed for `name`, in its real folder.
pub(super) fn destination(args: &ArgMatches, name: &str) -> Result<Option<PathBuf>, EngineError> {
    args.get_one::<PathBuf>(name)
        .map(|path| {
            let path = std::path::absolute(path).map_err(|_| EngineError::new(ErrorCode::BadInput))?;
            ibis_engine::chosen::destination(&path).map(PathBuf::from)
        })
        .transpose()
}

/// One command as it was typed, with its libraries open.
pub(super) struct Run<'a, R> {
    pub engine: &'a Backend<'a>,
    pub matches: &'a ArgMatches,
    pub args: &'a ArgMatches,
    pub names: &'a std::collections::BTreeMap<String, String>,
    pub unread_bibliography: &'a [ibis_engine::BibliographyName],
    pub input: &'a mut R,
    pub mode: OutputMode,
    pub out: out::Out,
    pub cancel: &'a Cancellation,
    pub method: Method,
    /// The command's own name, which names an ability.
    pub command: &'a str,
}

/// What a command does next.
pub(super) enum Step {
    /// Send these parameters to the engine and print its answer.
    Ask(Value),
    /// The command is finished.
    Done(Box<Execution>),
}

type Declare = fn(Method, Command) -> Command;
type Take<R> = fn(Run<'_, R>) -> Result<Step, Failure>;

fn list<R>(_: Run<'_, R>) -> Result<Step, Failure> {
    Ok(Step::Ask(json!({"action":"list"})))
}
fn empty<R>(_: Run<'_, R>) -> Result<Step, Failure> {
    Ok(Step::Ask(json!({})))
}
fn bare(_: Method, command: Command) -> Command {
    command
}

mod plain;

macro_rules! commands {
    ($($method:ident [$($command:tt)?] [$($tool:tt)?])*) => {
        pub(crate) fn file_fields(method: Method) -> impl Iterator<Item=&'static str> {
            let fields:&[plain::OptionSpec]=match method {
                $(Method::$method => commands!(@options $($command)?),)*
            };
            fields.iter().filter_map(|opt|matches!(opt.kind,plain::Kind::File|plain::Kind::Output).then_some(opt.field))
        }

        fn row<R: BufRead>(method: Method) -> (Option<Declare>, Take<R>) {
            match method {
                $(Method::$method => commands!(@bind $($command)?),)*
            }
        }
    };
    (@options (plain,$after:expr,[$(($field:literal,$name:literal,$value:literal,$kind:ident,$long:literal,$help:literal,$default:expr,$needs:expr)),*])) => {
        &[$(plain::OptionSpec {
            field:$field,name:$name,value:$value,kind:plain::Kind::$kind,long:$long,help:$help,default:$default,needs:$needs
        }),*]
    };
    (@options $($other:tt)*) => {&[]};
    (@bind) => {(None, |_| Err(EngineError::new(ErrorCode::Usage).into()))};
    (@bind (hidden, $take:path)) => {(None, $take)};
    (@bind (plain,$after:expr,$args:tt)) => {{
        const OPTIONS:&[plain::OptionSpec] = commands!(@options (plain,$after,$args));
        (Some(|method,cmd|plain::declare(method,cmd,$after,OPTIONS)), |run|plain::take(run.args,OPTIONS))
    }};
    (@bind ($declare:path,$take:path)) => {(Some($declare), $take)};
}
ibis_engine::ibis_frontends!(commands);

pub(super) fn declare(method: Method, subcommand: Command) -> Option<Command> {
    row::<std::io::Empty>(method)
        .0
        .map(|declare| declare(method, subcommand))
}

pub(super) fn run<R: BufRead>(run: Run<'_, R>) -> Result<Step, Failure> {
    row(run.method).1(run)
}

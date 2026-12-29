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

/// Every method once: its arguments, or none when it has no command of its
/// own, beside what makes a request of them.
fn row<R: BufRead>(method: Method) -> (Option<Declare>, Take<R>) {
    let command = |declare: Declare, take: Take<R>| (Some(declare), take);
    let hidden = |take: Take<R>| (None, take);
    let bare: Declare = |_, subcommand| subcommand;
    match method {
        Method::Records | Method::Fields | Method::Placement | Method::Clues | Method::Typed | Method::Choices => {
            hidden(|_| Err(EngineError::new(ErrorCode::Usage).into()))
        }
        Method::Ability => hidden(abilities::run),
        Method::ExportBib => hidden(bib::export_bib),
        Method::RetractionCheck
        | Method::DeadLinkCheck
        | Method::OpenAccess
        | Method::CheckIdentifiers
        | Method::SuggestNames => hidden(documents::retraction_check),
        Method::Libraries => command(styles::declare_libraries, |_| Ok(Step::Ask(json!({"action":"list"})))),
        Method::Search => command(search::declare_search, search::search),
        Method::Show | Method::ZoteroLink => command(show::declare_show, show::show),
        Method::Cite => command(cite::declare_cite, cite::cite),
        Method::Project => command(documents::declare_project, documents::project),
        Method::Bib => command(bib::declare_bib, bib::bib),
        Method::Check => command(documents::declare_check, documents::check),
        Method::Verify => command(documents::declare_verify, documents::verify),
        Method::ImportPreflight => command(documents::declare_import_preflight, documents::import_preflight),
        Method::Authorities => command(documents::declare_authorities, documents::authorities),
        Method::Trials => command(documents::declare_trials, documents::trials),
        Method::NewWorks => command(online::declare_new_works, online::new_works),
        Method::GrantReport => command(online::declare_grant_report, online::grant_report),
        Method::Carry => command(documents::declare_carry, documents::carry),
        Method::Format => command(documents::declare_format, documents::format),
        Method::CorrectPages => command(documents::declare_correct_pages, documents::correct_pages),
        Method::ReferenceSet => command(documents::declare_reference_set, documents::reference_set),
        Method::Entry => command(reading::declare_entry, reading::entry),
        Method::Outline | Method::IndexPdfs => command(reading::declare_outline, reading::outline),
        Method::IndexStatus => command(bare, |_| Ok(Step::Ask(json!({})))),
        Method::Highlights => command(reading::declare_highlights, reading::outline),
        Method::Read => command(reading::declare_read, reading::read),
        Method::FindIn => command(reading::declare_find_in, reading::read),
        Method::Quote => command(reading::declare_quote, reading::quote),
        Method::PageImage => command(reading::declare_page_image, reading::page_image),
        Method::Share => command(share::declare_share, share::share),
        Method::Upload => command(share::declare_upload, share::upload),
        Method::Lookup => command(online::declare_lookup, online::lookup),
        Method::ArchiveLink => command(online::declare_archive_link, online::archive_link),
        Method::AddLookup => command(online::declare_add_lookup, online::add_lookup),
        Method::UndoLookup => command(online::declare_undo_lookup, online::undo_lookup),
        Method::Styles => command(styles::declare_styles, styles::styles),
        Method::Outputs => command(styles::declare_outputs, |_| Ok(Step::Ask(json!({})))),
        Method::Schema => command(developer::declare_schema, developer::schema),
        Method::Call => command(developer::declare_call, developer::call),
    }
}

pub(super) fn declare(method: Method, subcommand: Command) -> Option<Command> {
    row::<std::io::Empty>(method)
        .0
        .map(|declare| declare(method, subcommand))
}

pub(super) fn run<R: BufRead>(run: Run<'_, R>) -> Result<Step, Failure> {
    row(run.method).1(run)
}

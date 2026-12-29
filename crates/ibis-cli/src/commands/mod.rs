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

/// A method's arguments, or none when it has no command of its own.
pub(super) fn declare(method: Method, subcommand: Command) -> Option<Command> {
    Some(match method {
        Method::Records
        | Method::Fields
        | Method::Placement
        | Method::Clues
        | Method::Typed
        | Method::Choices
        | Method::Ability
        | Method::ExportBib
        | Method::RetractionCheck
        | Method::DeadLinkCheck
        | Method::OpenAccess
        | Method::CheckIdentifiers
        | Method::SuggestNames => return None,
        Method::Libraries => styles::declare_libraries(subcommand),
        Method::Search => search::declare_search(method, subcommand),
        Method::Show | Method::ZoteroLink => show::declare_show(method, subcommand),
        Method::Cite => cite::declare_cite(subcommand),
        Method::Project => documents::declare_project(subcommand),
        Method::Bib => bib::declare_bib(subcommand),
        Method::Check => documents::declare_check(method, subcommand),
        Method::Verify => documents::declare_verify(method, subcommand),
        Method::ImportPreflight => documents::declare_import_preflight(subcommand),
        Method::Authorities => documents::declare_authorities(subcommand),
        Method::Trials => documents::declare_trials(subcommand),
        Method::NewWorks => online::declare_new_works(method, subcommand),
        Method::GrantReport => online::declare_grant_report(method, subcommand),
        Method::Format => documents::declare_format(subcommand),
        Method::CorrectPages => documents::declare_correct_pages(subcommand),
        Method::ReferenceSet => documents::declare_reference_set(subcommand),
        Method::Entry => reading::declare_entry(subcommand),
        Method::Outline | Method::IndexPdfs => reading::declare_outline(subcommand),
        Method::IndexStatus => subcommand,
        Method::Highlights => reading::declare_highlights(method, subcommand),
        Method::Read => reading::declare_read(method, subcommand),
        Method::FindIn => reading::declare_find_in(subcommand),
        Method::Quote => reading::declare_quote(method, subcommand),
        Method::PageImage => reading::declare_page_image(method, subcommand),
        Method::Share => share::declare_share(subcommand),
        Method::Upload => share::declare_upload(subcommand),
        Method::Lookup => online::declare_lookup(method, subcommand),
        Method::ArchiveLink => online::declare_archive_link(method, subcommand),
        Method::AddLookup => online::declare_add_lookup(subcommand),
        Method::UndoLookup => online::declare_undo_lookup(subcommand),
        Method::Styles => styles::declare_styles(method, subcommand),
        Method::Outputs => styles::declare_outputs(subcommand),
        Method::Schema => developer::declare_schema(subcommand),
        Method::Call => developer::declare_call(subcommand),
    })
}

pub(super) fn run<R: BufRead>(run: Run<'_, R>) -> Result<Step, Failure> {
    let args = run.args;
    match run.method {
        Method::Records | Method::Fields | Method::Placement | Method::Clues | Method::Typed | Method::Choices => {
            Err(EngineError::new(ErrorCode::Usage).into())
        }
        Method::Libraries => Ok(Step::Ask(json!({"action":"list"}))),
        Method::Search => search::search(run),
        Method::Show | Method::ZoteroLink => show::show(run),
        Method::Cite if args.get_flag("request") => cite::cite_request(run),
        Method::Cite if args.get_flag("records") => cite::cite_records(run),
        Method::Cite => cite::cite(run),
        Method::Project => documents::project(run),
        Method::Bib => bib::bib(run),
        Method::Check => documents::check(run),
        Method::Verify => documents::verify(run),
        Method::ImportPreflight => documents::import_preflight(run),
        Method::Authorities => documents::authorities(run),
        Method::Trials => documents::trials(run),
        Method::NewWorks => online::new_works(run),
        Method::GrantReport => online::grant_report(run),
        Method::Format => documents::format(run),
        Method::CorrectPages => documents::correct_pages(run),
        Method::ReferenceSet => documents::reference_set(run),
        Method::Entry => reading::entry(run),
        Method::Outline | Method::IndexPdfs | Method::Highlights => reading::outline(run),
        Method::Share => share::share(run),
        Method::Upload => share::upload(run),
        Method::ExportBib => bib::export_bib(run),
        Method::Read | Method::FindIn => reading::read(run),
        Method::Quote => reading::quote(run),
        Method::PageImage => reading::page_image(run),
        Method::Lookup => online::lookup(run),
        Method::RetractionCheck
        | Method::DeadLinkCheck
        | Method::OpenAccess
        | Method::CheckIdentifiers
        | Method::SuggestNames => documents::retraction_check(run),
        Method::ArchiveLink => online::archive_link(run),
        Method::AddLookup => online::add_lookup(run),
        Method::UndoLookup => online::undo_lookup(run),
        Method::Styles => styles::styles(run),
        Method::Outputs | Method::IndexStatus => Ok(Step::Ask(json!({}))),
        Method::Ability => abilities::run(run),
        Method::Schema => developer::schema(run),
        Method::Call => developer::call(run),
    }
}

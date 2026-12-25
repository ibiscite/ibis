//! One case per A1 row. Public cases are independent. Shell cases share one
//! handshaken session so a later request can use a real revision, grant or fix.
use super::{ActionId, Route};
use crate::picker::connection::{Access, Checks, Connection, Histories, Services, Turned};
use crate::{Cancellation, Engine, ShellMethod, ShellRow, shell_methods};
use ibis_core::contract::actions::{Confirmation, Surface};
use ibis_core::contract::picker::{DeliveryAck, ShellError};
use ibis_core::contract::{ErrorCode, Language};
use serde_json::{Value, json};
use std::path::Path;
use std::sync::{Arc, mpsc};
use std::time::Duration;

mod public;
mod shell;

#[test]
fn declared_actions() {
    crate::resting::wake();
    // Settings, AI apps, history and write proposals consult process-wide
    // paths. Give the whole table one private profile, even under cargo test.
    if std::env::var_os("IBIS_ACTION_TEST_CHILD").is_none() {
        let home = crate::test_support::TestHome::new().unwrap();
        // One AI app is installed here, whatever this computer has.
        std::fs::create_dir(home.path().join(".cursor")).unwrap();
        let result = home
            .command(std::env::current_exe().unwrap())
            .env("IBIS_ACTION_TEST_CHILD", "1")
            .env_remove("CODEX_HOME")
            .env_remove("COPILOT_HOME")
            .args(["--exact", "actions::tests::declared_actions", "--nocapture"])
            .status()
            .unwrap();
        assert!(result.success());
        return;
    }

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let library = root.join("invented.bib");
    let file = library.to_str().unwrap();
    std::fs::write(
        file,
        "@book{lantern,title={Invented Lantern},author={Vale, Ada},year={2026},url={https://example.net/invented}}",
    )
    .unwrap();
    let settings = root.join("settings.json");
    std::fs::write(&settings, r#"{"online_actions":false,"recent_citations":true}"#).unwrap();
    let fresh = || -> Result<_, ibis_core::contract::EngineError> {
        Ok(Engine::new()?.without_file_watches().with_documents_in_process())
    };
    let engine = fresh().unwrap().with_online_settings(settings.clone());
    engine.open_file_observed(&library, &Cancellation::default()).unwrap();
    let mut remaining = ActionId::ALL.to_vec();
    remaining.retain(|&id| !public::case(id, &engine, &root, file));

    let owner = Arc::new(crate::settings::Owner::open(settings.clone()));
    let (send, loaded) = mpsc::channel();
    let services = Services {
        engine: &fresh,
        settings: &|_| owner.clone(),
        histories: &Histories::default(),
        problems: &crate::diagnostics::Problems::default(),
        checks: &Checks::default(),
        wake_changes: Arc::new(|| {}),
        library_changed: Arc::new(move |result| send.send(result).unwrap()),
    };
    let connection = Connection::new(services, Access::Private { paste: false }, settings).unwrap();
    let mut session = Session {
        connection,
        engine: &engine,
        remaining,
        loaded,
    };
    session
        .turn(ShellMethod::Hello, json!({"language":Language::English}))
        .unwrap();
    shell::cases(&mut session, &root, file);
    assert!(
        session.remaining.is_empty(),
        "missing action cases: {:?}",
        session.remaining
    );
}

fn check_access(id: ActionId, owner: Surface, word: bool, engine: &Engine) {
    let spec = id.spec();
    let name = serde_json::to_value(id).unwrap();
    let wire = match spec.route {
        Route::Public(method) => {
            assert_eq!(method.action(), Some(id));
            method.as_str()
        }
        Route::Shell(method) => {
            assert_eq!(
                spec.confirmation == Confirmation::Held,
                method.turn() == crate::Turn::Held
            );
            method.as_str()
        }
    };
    assert_eq!(name, wire);
    assert_eq!(serde_json::from_value::<ActionId>(name).unwrap(), id);
    for surface in [Surface::Public, Surface::WordPane, Surface::Shell] {
        let allowed = surface == owner || (surface == Surface::WordPane && word);
        assert_eq!(
            spec.eligible(surface),
            if allowed { Ok(()) } else { Err(ErrorCode::Usage) },
            "{id:?} {surface:?}"
        );
        // No shell action can bypass its connection, even as Surface::Shell.
        let code = engine
            .run_action(surface, id, &json!(false), &Cancellation::default())
            .unwrap_err()
            .code;
        let expected = if allowed && owner == Surface::Public {
            ErrorCode::BadInput
        } else {
            ErrorCode::Usage
        };
        assert_eq!(code, expected, "{id:?} {surface:?}");
    }
}

struct Session<'a> {
    engine: &'a Engine,
    connection: Connection<'a>,
    loaded: mpsc::Receiver<crate::picker::connection::LibraryCompletion>,
    remaining: Vec<ActionId>,
}

impl Session<'_> {
    // Claim the row once. The returned method can exercise multiple steps,
    // including a refusal, without registering another case for that action.
    fn case<M: ShellRow>(&mut self) -> ShellMethod {
        let method = M::METHOD;
        let id = method.action().unwrap();
        let index = self
            .remaining
            .iter()
            .position(|&other| other == id)
            .unwrap_or_else(|| panic!("duplicate action case: {id:?}"));
        self.remaining.swap_remove(index);
        check_access(id, Surface::Shell, false, self.engine);
        assert_eq!(id.spec().route, Route::Shell(method));
        assert_eq!(
            self.turn(method, json!(false)).unwrap_err().code,
            ErrorCode::BadInput,
            "{id:?}"
        );
        method
    }

    fn request<M: ShellRow>(&mut self, args: Value) -> Result<Value, ShellError> {
        let method = self.case::<M>();
        serde_json::from_value::<M::Params>(args.clone()).unwrap_or_else(|e| panic!("{method:?} request: {e}"));
        let result = self.turn(method, args)?;
        serde_json::from_value::<M::Result>(result.clone()).unwrap_or_else(|e| panic!("{method:?} reply: {e}"));
        Ok(result)
    }

    fn turn(&mut self, method: ShellMethod, args: Value) -> Result<Value, ShellError> {
        let until = std::time::Instant::now() + method.deadline().duration();
        match self
            .connection
            .answer(method, &args, until, |_| unreachable!())
            .unwrap()
        {
            Turned::Reply(reply) => reply,
            _ => panic!("expected a reply to {method:?}"),
        }
    }

    fn run(&mut self, method: ShellMethod, args: Value) -> Value {
        self.turn(method, args)
            .unwrap_or_else(|error| panic!("{method:?}: {error:?}"))
    }
}

#![cfg(test)]
use ibis_core::contract::actions::Surface;
use ibis_core::contract::{ErrorCode, Snapshot};
use ibis_engine::actions::{ActionId, AgentAccess, Route};
use ibis_engine::{Cancellation, Engine};
use serde_json::{Value, json};
use std::sync::Arc;

#[test]
fn action_contracts_and_access_are_bound_to_their_handlers() {
    let engine = Engine::from_snapshot(Arc::new(Snapshot::new(vec![]).unwrap()));
    let cancel = Cancellation::default();
    for &id in ActionId::ALL {
        let spec = id.spec();
        let name = serde_json::to_value(id).unwrap();
        assert_eq!(serde_json::from_value::<ActionId>(name).unwrap(), id);
        match spec.route {
            Route::Public(method) => {
                assert!(method.params_schema().is_object(), "{id:?}");
                assert!(method.result_schema().is_object(), "{id:?}");
                if spec.agent == Some(AgentAccess::Online) {
                    assert_eq!(method.network(), ibis_engine::Network::OptIn);
                }
                assert_eq!(spec.eligible(Surface::Shell), Err(ErrorCode::Usage));
                // All public requests are records or tagged objects. Bad input
                // must stop before entering a handler, even for writes.
                for surface in [Surface::Public, Surface::WordPane] {
                    let expected = if method.offered() && (surface == Surface::Public || method.word_pane()) {
                        ErrorCode::BadInput
                    } else {
                        ErrorCode::Usage
                    };
                    assert_eq!(
                        engine.run_action(surface, id, &json!(false), &cancel).unwrap_err().code,
                        expected,
                        "{surface:?} {id:?}"
                    );
                }
            }
            Route::Shell(method) => {
                assert!(method.params_schema().is_object(), "{id:?}");
                assert!(method.result_schema().is_object(), "{id:?}");
                assert_eq!(spec.agent, None);
                assert_eq!(spec.eligible(Surface::Shell), Ok(()));
                for surface in [Surface::Public, Surface::WordPane, Surface::Shell] {
                    assert_eq!(
                        engine.run_action(surface, id, &Value::Null, &cancel).unwrap_err().code,
                        ErrorCode::Usage,
                        "{surface:?} {id:?} requires a connection"
                    );
                }
            }
        }
    }
}

mod typed_calls {
    use super::*;

    use ibis_engine::{DispatchResult, Method, Row, methods};

    /// A typed call and the JSON dispatch of the same request answer alike:
    /// the same data, exit code, copy text and findings, or the same refusal.
    fn alike<M: Row>(engine: &Engine, params: M::Params, json: Value, cancel: &Cancellation) -> Option<ErrorCode> {
        let typed = engine
            .call::<M>(params, cancel)
            .and_then(DispatchResult::wire)
            .map(|answer| (answer.data, answer.exit_code, answer.text, answer.source_findings));
        let dispatched = match M::METHOD.action() {
            Some(id) => engine.run_action(Surface::Public, id, &json, cancel),
            None => engine.dispatch(M::METHOD, &json, cancel),
        }
        .map(|answer| (answer.data, answer.exit_code, answer.text, answer.source_findings));
        match (typed, dispatched) {
            (Ok(typed), Ok(dispatched)) => {
                assert_eq!(typed, dispatched, "{}", M::NAME);
                None
            }
            (Err(typed), Err(dispatched)) => {
                assert_eq!(typed.code, dispatched.code, "{}", M::NAME);
                Some(typed.code)
            }
            (typed, dispatched) => panic!("{}: {typed:?} against {dispatched:?}", M::NAME),
        }
    }

    /// An engine reading one invented library file, kept while the folder lives.
    fn opened(name: &str, content: &str) -> (tempfile::TempDir, Engine) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(name);
        std::fs::write(&path, content).unwrap();
        let engine = Engine::new().unwrap().without_file_watches();
        engine.open_file_id(&path, &Cancellation::default()).unwrap();
        (dir, engine)
    }

    fn library(bib: &str) -> (tempfile::TempDir, Engine) {
        opened("invented.bib", bib)
    }

    #[test]
    fn a_citation_with_copy_text_answers_alike() {
        let (_dir, engine) =
            library("@book{vale2024lanterns,title={Invented Lanterns},author={Vale, Ada},year={2024}}");
        let cancel = Cancellation::default();
        let hits = engine
            .dispatch(Method::Search, &json!({"query": "lanterns"}), &cancel)
            .unwrap();
        let item = hits.data["hits"][0]["item"]["object"]["data"]["id"].clone();
        let request = json!({"items": [{"item": item}], "output": {"kind": "key", "syntax": "pandoc"}});
        assert_eq!(
            alike::<methods::Cite>(
                &engine,
                serde_json::from_value(request.clone()).unwrap(),
                request.clone(),
                &cancel
            ),
            None
        );
        let typed = engine
            .call::<methods::Cite>(serde_json::from_value(request).unwrap(), &cancel)
            .unwrap();
        assert_eq!(typed.text.as_deref(), Some("[@vale2024lanterns]"));
        assert_eq!(typed.exit_code, ibis_core::contract::ExitCode::Ok);
        assert!(!typed.source_findings);
    }
}

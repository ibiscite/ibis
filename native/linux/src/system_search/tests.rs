//! A private GIO peer exercises the real interfaces even without a display.
use super::*;
use std::io::{PipeReader, PipeWriter, pipe};

fn peer(read: PipeReader, write: PipeWriter) -> gio::DBusConnection {
    let stream = gio::SimpleIOStream::new(&gio::ReadInputStream::new(read), &gio::WriteOutputStream::new(write));
    gio::DBusConnection::new_sync(
        &stream,
        None,
        gio::DBusConnectionFlags::NONE,
        None,
        gio::Cancellable::NONE,
    )
    .unwrap()
}

#[test]
#[ignore = "run search/check.sh with an adjacent CLI and a disposable profile"]
fn providers_forward_exact_selections() {
    let root = std::env::current_exe().unwrap().parent().unwrap().to_owned();
    assert_eq!(std::env::var_os("IBIS_CONFIG_DIR").unwrap(), root);
    assert!(root.join("invented.bib").is_file());
    let app = gio::Application::new(None, gio::ApplicationFlags::NON_UNIQUE);
    let (queries, send) = pipe().unwrap();
    let (replies, respond) = pipe().unwrap();
    let (server, client) = (peer(queries, respond), peer(replies, send));
    register(&app, &server, "/test");
    let chosen = Rc::new(RefCell::new(Vec::new()));
    let opened = chosen.clone();
    on_open(move |id, token| opened.borrow_mut().push((id, token)));
    let call = |interface, method, args: glib::Variant| {
        client.call_future(
            None,
            "/test/search",
            interface,
            method,
            Some(&args),
            None,
            gio::DBusCallFlags::NONE,
            15000,
        )
    };
    let gnome = "org.gnome.Shell.SearchProvider2";
    let kde = "org.kde.krunner1";
    glib::MainContext::default().block_on(async {
        let terms = vec!["Lantern"];
        let selection = root.join("selection");
        if let Ok(id) = std::fs::read_to_string(&selection) {
            // First request in a fresh provider and daemon, with no search cache.
            call(gnome, "ActivateResult", (&id, &terms, 0u32).to_variant())
                .await
                .unwrap();
            assert_eq!(chosen.take(), [(id, None)]);
            return;
        }
        let initial = || call(gnome, "GetInitialResultSet", (&terms,).to_variant());
        assert!(initial().await.unwrap().child_get::<Vec<String>>(0).is_empty());
        let Some(SystemActionResult::SpotlightLibraries { libraries }) =
            system(SystemAction::SpotlightLibraries {}).await
        else {
            panic!("no libraries")
        };
        let library = libraries.into_iter().next().unwrap().id;
        let grant = |enabled| {
            let request = SpotlightChangeRequest {
                library: library.clone(),
                enabled,
            };
            engine::system_call(move |stream| stream.call::<shell_methods::SpotlightChange>(&request))
        };
        grant(true).await.unwrap();
        let ids = initial().await.unwrap().child_get::<Vec<String>>(0);
        assert_eq!(ids.len(), 2);
        std::fs::write(selection, &ids[1]).unwrap();
        assert_eq!(choose().await.as_ref(), Some(&ids[1]));
        std::fs::write(root.join("walker"), "#!/bin/sh\nexit 1\n").unwrap();
        assert!(choose().await.is_none());
        let metas = || call(gnome, "GetResultMetas", (&ids,).to_variant());
        let data = metas()
            .await
            .unwrap()
            .child_get::<Vec<HashMap<String, glib::Variant>>>(0);
        assert_ne!(data[0]["gicon"], data[1]["gicon"]);
        let matches = call(kde, "Match", ("Lantern",).to_variant())
            .await
            .unwrap()
            .child_value(0);
        for (i, id) in ids.iter().enumerate() {
            let hit = matches.child_value(i);
            assert_eq!(hit.child_get::<String>(0), *id);
            assert_eq!(hit.child_value(2), data[i]["gicon"]);
        }
        let run = |id: &str| call(kde, "Run", (id, "").to_variant());
        run("stale").await.unwrap();
        call(kde, "SetActivationToken", ("token",).to_variant()).await.unwrap();
        run(&ids[1]).await.unwrap();
        let activate = || call(gnome, "ActivateResult", (&ids[0], &terms, 0u32).to_variant());
        activate().await.unwrap();
        grant(false).await.unwrap();
        assert_eq!(metas().await.unwrap().child_value(0).n_children(), 0);
        activate().await.unwrap();
        grant(true).await.unwrap();
        assert_eq!(
            *chosen.borrow(),
            [(ids[1].clone(), Some("token".into())), (ids[0].clone(), None)]
        );
    });
    engine::shutdown();
}

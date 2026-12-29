#![cfg(unix)]
use super::*;

#[test]
fn successful_replay_returns_the_answer_and_reuses_the_replacement() {
    use std::os::unix::fs::PermissionsExt;
    let folder = tempfile::tempdir().unwrap();
    let program = folder.path().join("invented");
    let snapshot = b"%PDF-invented";
    let mut open = vec![];
    write_frame(&mut open, 1, &Request::Open, snapshot, REQUEST_LIMIT).unwrap();
    let mut commands = vec![];
    for (id, reply) in [
        (1, Reply::Opened { pages: 1 }),
        (2, Reply::Outline(vec![])),
        (3, Reply::Outline(vec![])),
    ] {
        let mut frame = vec![];
        write_frame(&mut frame, id, &reply, &[], REPLY_LIMIT).unwrap();
        std::fs::write(folder.path().join(format!("reply-{id}")), frame).unwrap();
    }
    write_frame(&mut commands, 2, &Request::Outline, &[], REQUEST_LIMIT).unwrap();
    std::fs::write(
        &program,
        format!(
            r#"#!/bin/sh
cd "$(dirname "$0")"
dd bs=1 count={} >> requests 2>/dev/null
cat reply-1
if [ ! -f restarted ]; then
    touch restarted
    exit 1
fi
for n in 2 3; do
    dd bs=1 count={} >/dev/null 2>&1
    cat "reply-$n"
done
"#,
            open.len(),
            commands.len()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o700)).unwrap();
    let mut renderer = Renderer::open(&program, Arc::new(snapshot.to_vec()), &|| false).unwrap();
    for _ in 0..2 {
        assert_eq!(
            renderer.call(Request::Outline, &|| false).unwrap().reply,
            Reply::Outline(vec![])
        );
    }
    assert_eq!(std::fs::read(folder.path().join("requests")).unwrap(), open.repeat(2));
}

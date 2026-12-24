use super::*;

#[test]
fn rejects_oversize_truncated_misdirected_or_inconsistent_replies() {
    for bytes in [
        u32::MAX.to_be_bytes().to_vec(),
        vec![0, 0, 0, 10, b'{'],
        vec![0, 0, 0, 1, b'!'],
    ] {
        assert!(receive(&mut bytes.as_slice(), 1, &Request::Open, 0).is_err());
    }
    for (id, reply, payload) in [
        (2, Reply::Opened { pages: 1 }, vec![]),
        (1, Reply::Opened { pages: 0 }, vec![]),
        (1, Reply::Opened { pages: 1 }, vec![7]),
        (1, Reply::Outline(vec![]), vec![]),
    ] {
        let mut frame = vec![];
        write_frame(&mut frame, id, &reply, &payload, REPLY_LIMIT).unwrap();
        assert!(receive(&mut frame.as_slice(), 1, &Request::Open, 0).is_err());
    }
    let rect = PixelRect {
        x: 0,
        y: 0,
        width: 1,
        height: 2,
    };
    let mut frame = vec![];
    write_frame(&mut frame, 1, &Reply::Pixels(rect), &[0; 4], REPLY_LIMIT).unwrap();
    let req = Request::Tile(Tile {
        page: 1,
        scale: 1000,
        clip: Some(rect),
    });
    assert!(receive(&mut frame.as_slice(), 1, &req, 1).is_err());
}

#[cfg(unix)]
#[test]
fn malformed_or_blocked_children_are_stopped_and_reaped() {
    use nix::{errno::Errno, sys::wait::waitpid, unistd::Pid};
    // Each child sleeps longer than nextest lets a test run, so one that is not
    // stopped fails the test without a time limit a busy computer would miss.
    let run = |script: &str, memory, limit, cancelled: &dyn Fn() -> bool, expected| {
        let mut command = Command::new("/bin/sh");
        command.env_clear().args(["-c", script]);
        let mut process = Process::start(&mut command, memory).unwrap();
        let pid = Pid::from_raw(process.child.id() as i32);
        let failed = process.exchange(
            &Request::Open,
            &vec![0; 2 * 1024 * 1024],
            0,
            Instant::now() + limit,
            cancelled,
        );
        assert!(
            matches!(failed, Err(Failure::Refused(err)) if err == expected),
            "{script}"
        );
        drop(process);
        assert_eq!(waitpid(pid, None), Err(Errno::ECHILD));
    };
    let ample = Duration::from_secs(120);
    run(
        "printf '\\377\\377\\377\\377'; exec sleep 600",
        MEMORY,
        ample,
        &|| false,
        RenderError::Damaged,
    );
    run(
        "exec sleep 600",
        MEMORY,
        Duration::from_millis(350),
        &|| false,
        RenderError::Timeout,
    );
    let now = Instant::now();
    run(
        "exec sleep 600",
        MEMORY,
        ample,
        &|| now.elapsed() >= Duration::from_millis(25),
        RenderError::Cancelled,
    );
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    run("exec sleep 600", 1, ample, &|| false, RenderError::ResourceLimit);
}

#[cfg(unix)]
#[test]
fn restarts_once_with_the_identical_snapshot_and_drops_the_last_child() {
    use std::os::unix::fs::PermissionsExt;
    let folder = tempfile::tempdir().unwrap();
    let program = folder.path().join("invented");
    let snapshot = b"%PDF-invented";
    let mut request = vec![];
    write_frame(&mut request, 1, &Request::Open, snapshot, REQUEST_LIMIT).unwrap();
    let mut reply = vec![];
    write_frame(&mut reply, 1, &Reply::Opened { pages: 1 }, &[], REPLY_LIMIT).unwrap();
    std::fs::write(folder.path().join("reply"), reply).unwrap();
    std::fs::write(
        &program,
        format!(
            r#"#!/bin/sh
cd "$(dirname "$0")"
echo $$ >> launches
dd bs=1 count={} >> requests 2>/dev/null
cat reply
dd bs=1 count=1 >/dev/null 2>&1
exit 1
"#,
            request.len()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o700)).unwrap();
    let mut renderer = Renderer::open(&program, Arc::new(snapshot.to_vec()), &|| false).unwrap();
    for _ in 0..2 {
        assert_eq!(
            renderer.call(Request::Page(1), &|| false).err(),
            Some(RenderError::Damaged)
        );
    }
    assert_eq!(
        std::fs::read(folder.path().join("requests")).unwrap(),
        request.repeat(2)
    );
    assert_eq!(
        std::fs::read_to_string(folder.path().join("launches"))
            .unwrap()
            .lines()
            .count(),
        2
    );
    let normal = Renderer::open(&program, Arc::new(snapshot.to_vec()), &|| false).unwrap();
    let pid = nix::unistd::Pid::from_raw(normal.process.as_ref().unwrap().child.id() as i32);
    drop(normal);
    assert_eq!(nix::sys::wait::waitpid(pid, None), Err(nix::errno::Errno::ECHILD));
}

#[cfg(unix)]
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

#[test]
fn rejects_invalid_versions_and_unbounded_dimensions() {
    let mut frame = vec![];
    write_frame(&mut frame, 1, &Reply::Opened { pages: 1 }, &[], REPLY_LIMIT).unwrap();
    let version = frame.iter().position(|c| *c == b'1').unwrap();
    frame[version] = b'2';
    assert!(receive(&mut frame.as_slice(), 1, &Request::Open, 0).is_err());
    let mut clip = PixelRect {
        x: u32::MAX,
        y: 0,
        width: 1,
        height: 1,
    };
    let info = PageInfo {
        page: 1,
        width: 1000,
        height: 1000,
        rotation: 0,
        label: None,
    };
    let tile = Tile {
        page: 1,
        scale: 1000,
        clip: Some(clip),
    };
    assert_eq!(tile.layout(&info), Err(RenderError::Page));
    clip.width = u32::MAX;
    clip.height = 2;
    assert!(clip.byte_len().is_none());
}

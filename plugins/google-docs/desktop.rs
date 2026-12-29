// SPDX-License-Identifier: MIT
//! The desktop half of connection.test.mjs. Only the test runner exposes it.
use ibis_link::{Frame, Kind};
use std::io;

#[test]
#[ignore = "driven over stdin by the Google Docs connection test"]
fn link() {
    let link = ibis_link::open(Kind::Picker {
        program: env!("CARGO_BIN_EXE_ibis").into(),
        config: None,
    })
    .unwrap();
    link.on_frame(|frame| {
        if let Frame::Reply(bytes) | Frame::Change(bytes) = frame {
            // Start on a fresh line after the test runner's own output.
            println!("\n{}", std::str::from_utf8(bytes).unwrap());
        }
    })
    .unwrap();
    for request in io::stdin().lines() {
        link.send(request.unwrap().as_bytes()).unwrap();
    }
}

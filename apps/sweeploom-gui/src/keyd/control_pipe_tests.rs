//! The server over a real pipe with a unique name (never the user's real control pipe).

use sweeploom_oskit::pipe::{Lines, MAX_LINE_BYTES, Pipe, PipeError, current_sid};

use super::*;

fn unique(tag: &str) -> String {
    format!("sweeploom-gui-keyd-test-{tag}-{}", std::process::id())
}

fn soon() -> Instant {
    Instant::now() + Duration::from_secs(5)
}

/// One server connection on `name`, handled by `connection`.
fn server(name: &str, hub: &'static Hub) -> std::thread::JoinHandle<()> {
    let sid = current_sid().unwrap();
    let pipe = Pipe::serve(name, &sid, true).unwrap();
    std::thread::spawn(move || {
        assert!(pipe.wait_client(Duration::from_secs(5)).unwrap());
        connection(&pipe, hub, &Fixed);
    })
}

fn leak() -> &'static Hub {
    Box::leak(Box::new(Hub::new(Duration::from_secs(5))))
}

#[test]
fn a_deny_over_the_pipe_gets_an_answer_line() {
    let name = unique("deny");
    let thread = server(&name, leak());
    let client = Pipe::connect(&name, soon()).unwrap();
    client
        .write_line("{\"v\":1,\"op\":\"deny\",\"id\":\"ab\"}")
        .unwrap();
    let reply = client.read_line(&mut Lines::default(), soon()).unwrap();
    assert_eq!(reply, encode_ok(false));
    thread.join().unwrap();
}

#[test]
fn a_frame_over_one_mib_or_malformed_json_closes_without_an_answer() {
    let name = unique("big");
    let thread = server(&name, leak());
    let client = Pipe::connect(&name, soon()).unwrap();
    let _ = client.write_line(&"x".repeat(MAX_LINE_BYTES + 1));
    assert_eq!(
        client.read_line(&mut Lines::default(), soon()).err(),
        Some(PipeError::Closed)
    );
    thread.join().unwrap();
    let name = unique("junk");
    let thread = server(&name, leak());
    let client = Pipe::connect(&name, soon()).unwrap();
    client.write_line("{\"v\":1,\"op\":").unwrap();
    assert_eq!(
        client.read_line(&mut Lines::default(), soon()).err(),
        Some(PipeError::Closed)
    );
    thread.join().unwrap();
}

#[test]
fn a_name_already_served_is_reported_not_shared() {
    let name = unique("taken");
    let sid = current_sid().unwrap();
    let _squatter = Pipe::serve(&name, &sid, true).unwrap();
    let error = serve_on(name, sid, leak(), &Fixed).unwrap_err();
    assert_eq!(error, TAKEN);
}

use super::*;

#[test]
fn names_and_dacl_admit_system_and_the_user_only() {
    assert_eq!(
        full_name("sweeploom-keyd-S-1-5-21-1"),
        "\\\\.\\pipe\\sweeploom-keyd-S-1-5-21-1"
    );
    assert_eq!(control_name("S-1-5-21-9"), "sweeploom-keyd-S-1-5-21-9");
    let dacl = sddl("S-1-5-21-1-2-3-1001");
    assert_eq!(dacl, "D:P(A;;GA;;;SY)(A;;GRGW;;;S-1-5-21-1-2-3-1001)");
    assert!(!dacl.contains(";BA)"), "no Administrators entry");
}

#[test]
fn lines_split_across_reads() {
    let mut lines = Lines::default();
    lines.feed(b"{\"t\":").unwrap();
    assert_eq!(lines.pop(), None);
    lines.feed(b"1}\r\n{}\nrest").unwrap();
    assert_eq!(lines.pop().as_deref(), Some("{\"t\":1}"));
    assert_eq!(lines.pop().as_deref(), Some("{}"));
    assert_eq!(lines.pop(), None);
    lines.feed(b"\n").unwrap();
    assert_eq!(lines.pop().as_deref(), Some("rest"));
}

#[test]
fn a_line_over_one_mib_is_an_error() {
    let mut lines = Lines::default();
    let big = vec![b'x'; MAX_LINE_BYTES + 1];
    assert_eq!(lines.feed(&big), Err(PipeError::TooLong));
    let mut lines = Lines::default();
    let mut long = vec![b'x'; MAX_LINE_BYTES];
    long.push(b'\n');
    assert_eq!(lines.feed(&long), Err(PipeError::TooLong));
    let mut lines = Lines::default();
    let mut exact = vec![b'x'; MAX_LINE_BYTES - 1];
    exact.push(b'\n');
    lines.feed(&exact).unwrap();
    assert!(lines.pop().is_some());
}

#[test]
fn images_compare_without_case() {
    let exe = std::env::current_exe().unwrap();
    let upper = std::path::PathBuf::from(exe.to_string_lossy().to_uppercase());
    if cfg!(windows) {
        assert!(same_image(&exe, &upper));
    }
    assert!(!same_image(&exe, Path::new("other.exe")));
}

#[cfg(windows)]
mod windows_only {
    use std::time::{Duration, Instant};

    use super::*;

    fn unique(tag: &str) -> String {
        use std::sync::atomic::{AtomicU32, Ordering};
        static N: AtomicU32 = AtomicU32::new(0);
        let n = N.fetch_add(1, Ordering::Relaxed);
        format!("sweeploom-oskit-test-{tag}-{}-{n}", std::process::id())
    }

    fn soon() -> Instant {
        Instant::now() + Duration::from_secs(5)
    }

    #[test]
    fn a_second_first_instance_is_reported_as_taken() {
        let name = unique("taken");
        let sid = current_sid().unwrap();
        let _held = Pipe::serve(&name, &sid, true).unwrap();
        assert_eq!(Pipe::serve(&name, &sid, true).err(), Some(PipeError::Taken));
    }

    #[test]
    fn nobody_serving_is_not_found() {
        let name = unique("missing");
        assert_eq!(
            Pipe::connect(&name, soon()).err(),
            Some(PipeError::NotFound)
        );
    }

    #[test]
    fn both_ends_see_who_is_on_the_other_side() {
        let name = unique("ids");
        let sid = current_sid().unwrap();
        let server = Pipe::serve(&name, &sid, true).unwrap();
        let client = Pipe::connect(&name, soon()).unwrap();
        assert!(server.wait_client(Duration::from_secs(2)).unwrap());
        let me = std::process::id();
        assert_eq!(server.client_pid(), Some(me));
        assert_eq!(client.server_pid(), Some(me));
        let image = image_of(me).unwrap();
        assert!(same_image(&image, &std::env::current_exe().unwrap()));
        assert_eq!(sid_of(me).unwrap(), sid);
        assert!(sid.starts_with("S-1-"));
        client.write_line("{\"v\":1}").unwrap();
        let mut lines = Lines::default();
        assert_eq!(server.read_line(&mut lines, soon()).unwrap(), "{\"v\":1}");
        server.write_line("ok").unwrap();
        assert_eq!(
            client.read_line(&mut Lines::default(), soon()).unwrap(),
            "ok"
        );
    }

    #[test]
    fn a_frame_over_one_mib_ends_the_read_and_a_silent_peer_times_out() {
        let name = unique("big");
        let sid = current_sid().unwrap();
        let server = Pipe::serve(&name, &sid, true).unwrap();
        let client = Pipe::connect(&name, soon()).unwrap();
        assert!(server.wait_client(Duration::from_secs(2)).unwrap());
        let quiet = Instant::now() + Duration::from_millis(100);
        assert_eq!(
            server.read_line(&mut Lines::default(), quiet).err(),
            Some(PipeError::Timeout)
        );
        let writer = std::thread::spawn(move || {
            let big = "x".repeat(MAX_LINE_BYTES + 10);
            let _ = client.write_line(&big);
        });
        assert_eq!(
            server.read_line(&mut Lines::default(), soon()).err(),
            Some(PipeError::TooLong)
        );
        drop(server);
        writer.join().unwrap();
    }

    #[test]
    fn a_closed_client_reads_as_closed() {
        let name = unique("closed");
        let sid = current_sid().unwrap();
        let server = Pipe::serve(&name, &sid, true).unwrap();
        let client = Pipe::connect(&name, soon()).unwrap();
        assert!(server.wait_client(Duration::from_secs(2)).unwrap());
        drop(client);
        assert_eq!(
            server.read_line(&mut Lines::default(), soon()).err(),
            Some(PipeError::Closed)
        );
    }
}

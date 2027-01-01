use super::*;

fn args(list: &[&str]) -> Vec<OsString> {
    list.iter().map(OsString::from).collect()
}

#[test]
fn a_double_clicked_project_is_opened() {
    let cwd = Path::new(r"C:\Work");
    assert_eq!(
        openable_paths(
            args(&[r"C:\Apps\dod-studio.exe", r"D:\Movies\WSOD25.dodstudio"]),
            cwd
        ),
        [PathBuf::from(r"D:\Movies\WSOD25.dodstudio")]
    );
}

#[test]
fn only_projects_and_demos_are_opened() {
    let cwd = Path::new(r"C:\Work");
    let got = openable_paths(
        args(&[
            "dod-studio.exe",
            "--some-flag",
            r"D:\a.DODSTUDIO",
            r"D:\old.json",
            r"D:\match.dem",
            r"D:\notes.txt",
            r"D:\no_extension",
        ]),
        cwd,
    );
    assert_eq!(
        got,
        [
            PathBuf::from(r"D:\a.DODSTUDIO"),
            PathBuf::from(r"D:\old.json"),
            PathBuf::from(r"D:\match.dem"),
        ]
    );
}

#[test]
fn the_exe_itself_and_a_bare_launch_open_nothing() {
    let cwd = Path::new(r"C:\Work");
    assert!(openable_paths(args(&[r"C:\Apps\x.dem"]), cwd).is_empty());
    assert!(openable_paths(args(&[]), cwd).is_empty());
}

#[test]
fn a_relative_path_is_read_against_the_launch_folder() {
    let cwd = Path::new(r"C:\Work");
    assert_eq!(
        openable_paths(args(&["dod-studio.exe", r"projects\a.dodstudio"]), cwd),
        [PathBuf::from(r"C:\Work\projects\a.dodstudio")]
    );
}

#[test]
fn a_request_carries_its_paths_and_nothing_else() {
    let paths = [
        PathBuf::from(r"D:\Movies\WSOD 25.dodstudio"),
        PathBuf::from(r"D:\demos\match.dem"),
    ];
    assert_eq!(parse_request(&request_text(&paths)), paths);
    assert!(parse_request("open relative.dem\nhello\r\nopen C:\\x.exe\n").is_empty());
    assert_eq!(
        parse_request("open D:\\a.dodstudio\r\n"),
        [PathBuf::from(r"D:\a.dodstudio")]
    );
}

#[test]
fn pending_files_are_taken_once() {
    let pending = PendingOpenFiles::new(&[PathBuf::from(r"D:\a.dodstudio")]);
    pending.push(&[PathBuf::from(r"D:\b.dem")]);
    assert_eq!(pending.take(), [r"D:\a.dodstudio", r"D:\b.dem"]);
    assert!(pending.take().is_empty());
}

#[test]
fn each_exe_and_user_has_its_own_pipe() {
    let installed = Path::new(r"C:\Users\x\AppData\Local\DoD Studio\dod-studio.exe");
    let dev = Path::new(r"D:\src\dod-studio\target\debug\dod-studio.exe");
    assert_eq!(
        pipe_name(installed, "x"),
        pipe_name(
            Path::new(r"c:\users\X\appdata\local\dod studio\DOD-STUDIO.EXE"),
            "x"
        )
    );
    assert_ne!(pipe_name(installed, "x"), pipe_name(dev, "x"));
    assert_ne!(pipe_name(installed, "x"), pipe_name(installed, "y"));
    assert!(pipe_name(installed, "x").starts_with(r"\\.\pipe\dodstudio-open-"));
}

/// A real round trip: a second copy's files reach the running one.
#[cfg(windows)]
#[test]
fn a_second_copy_hands_its_files_to_the_running_one() {
    let pipe = pipe_name(
        Path::new(&format!("test-{}", std::process::id())),
        "open-files-test",
    );
    let (tx, rx) = std::sync::mpsc::channel();
    serve(pipe.clone(), move |files| {
        let _ = tx.send(files);
    });
    let files = [PathBuf::from(r"D:\Movies\a.dodstudio")];
    let mut sent = false;
    for _ in 0..50 {
        if forward_to_running(&pipe, &files).is_ok() {
            sent = true;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(sent, "the server never opened its pipe");
    let got = rx
        .recv_timeout(std::time::Duration::from_secs(5))
        .expect("the server never passed the files on");
    assert_eq!(got, files);
    // Nothing serves this name: the copy opens its files itself.
    assert!(forward_to_running(r"\\.\pipe\dodstudio-open-nobody-serves-this", &files).is_err());
}

/// The real pipe, with a client that has written and gone before the
/// server waits for one (#1989).
#[cfg(windows)]
#[test]
fn a_client_that_left_before_the_wait_is_still_read() {
    use std::io::Write;
    let name = pipe_name(
        Path::new(&format!("early-{}", std::process::id())),
        "open-files-test",
    );
    let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
    let pipe = make_pipe(&wide, PipeInstance::First).unwrap();
    let mut client = std::fs::OpenOptions::new().write(true).open(&name).unwrap();
    client.write_all(b"open D:\\a.dem\n").unwrap();
    drop(client);
    assert_eq!(wait_for_client(&pipe), Ok(()));
    assert_eq!(
        read_request(&std::fs::File::from(pipe), READ_DEADLINE).as_deref(),
        Ok(&b"open D:\\a.dem\n"[..])
    );
}

/// A pipe's first instance with a client that has written `sent` and
/// still holds its end, as a copy held up before closing it does.
#[cfg(windows)]
fn held_client(tag: &str, sent: &[u8]) -> (std::os::windows::io::OwnedHandle, std::fs::File) {
    use std::io::Write;
    let name = pipe_name(
        Path::new(&format!("{tag}-{}", std::process::id())),
        "open-files-test",
    );
    let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
    let pipe = make_pipe(&wide, PipeInstance::First).unwrap();
    let mut client = std::fs::OpenOptions::new().write(true).open(&name).unwrap();
    client.write_all(sent).unwrap();
    assert_eq!(wait_for_client(&pipe), Ok(()));
    (pipe, client)
}

/// A whole request from a client that has not let go by the deadline is
/// kept, not thrown away (#2079 review round 2).
#[cfg(windows)]
#[test]
fn a_whole_request_from_a_client_still_holding_its_end_is_kept() {
    let (pipe, _client) = held_client("whole", b"open D:\\a.dem\n");
    assert_eq!(
        read_request(
            &std::fs::File::from(pipe),
            std::time::Duration::from_millis(200)
        )
        .as_deref(),
        Ok(&b"open D:\\a.dem\n"[..])
    );
}

/// A request cut mid-line, and a client that sent nothing, are dropped at
/// the deadline, each named for what it was.
#[cfg(windows)]
#[test]
fn a_cut_or_empty_request_is_dropped_and_says_which() {
    let deadline = std::time::Duration::from_millis(200);
    let (pipe, _client) = held_client("cut", b"open D:\\a.d");
    assert_eq!(
        read_request(&std::fs::File::from(pipe), deadline),
        Err(Dropped::Cut(11))
    );
    let (pipe, _client) = held_client("empty", b"");
    assert_eq!(
        read_request(&std::fs::File::from(pipe), deadline),
        Err(Dropped::Silent)
    );
}

/// A wait that fails reports its error code instead of passing as a
/// client (here a handle that is not a pipe).
#[cfg(windows)]
#[test]
fn a_failed_wait_gives_its_error_code() {
    let not_a_pipe = std::os::windows::io::OwnedHandle::from(
        std::fs::File::open(std::env::current_exe().unwrap()).unwrap(),
    );
    assert!(wait_for_client(&not_a_pipe).is_err());
    // A second first instance of a served name is refused with a code.
    let name = pipe_name(
        Path::new(&format!("twice-{}", std::process::id())),
        "open-files-test",
    );
    let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
    let _held = make_pipe(&wide, PipeInstance::First).unwrap();
    assert!(make_pipe(&wide, PipeInstance::First).is_err());
}

/// Takes `pipe` as a starting copy does and serves it into `on_files`.
#[cfg(windows)]
fn serve<F: Fn(Vec<PathBuf>) + Send + 'static>(pipe: String, on_files: F) {
    match claim_or_forward(&pipe, &[]) {
        Launch::Serving(server) => server.serve(|| None, on_files),
        _ => panic!("the test's pipe was already taken"),
    }
}

/// Several copies started at the same moment while none runs, as
/// Explorer starts one per file: one takes the pipe, every other one
/// hands it its file, and none opens a window of its own (#2051).
#[cfg(windows)]
#[test]
fn copies_started_together_end_up_in_one() {
    const COPIES: usize = 15;
    let pipe = pipe_name(
        Path::new(&format!("together-{}", std::process::id())),
        "open-files-test",
    );
    let start = Arc::new(std::sync::Barrier::new(COPIES));
    let (tx, rx) = std::sync::mpsc::channel::<Vec<PathBuf>>();
    let copies: Vec<_> = (0..COPIES)
        .map(|n| {
            let (pipe, start, tx) = (pipe.clone(), Arc::clone(&start), tx.clone());
            std::thread::spawn(move || {
                let file = PathBuf::from(format!(r"D:\demos\{n}.dem"));
                start.wait();
                match claim_or_forward(&pipe, std::slice::from_ref(&file)) {
                    Launch::Serving(server) => {
                        // Its own file is opened from its command line.
                        let _ = tx.send(vec![file]);
                        server.serve(
                            || None,
                            move |files| {
                                let _ = tx.send(files);
                            },
                        );
                        "serving"
                    }
                    Launch::Forwarded => "forwarded",
                    Launch::Alone(_) => "alone",
                    Launch::Beside(_) => "beside",
                }
            })
        })
        .collect();
    let outcomes: Vec<&str> = copies.into_iter().map(|c| c.join().unwrap()).collect();
    assert_eq!(
        outcomes.iter().filter(|&&o| o == "serving").count(),
        1,
        "{outcomes:?}"
    );
    assert_eq!(
        outcomes.iter().filter(|&&o| o == "forwarded").count(),
        COPIES - 1,
        "{outcomes:?}"
    );
    let mut got: Vec<PathBuf> = (0..COPIES)
        .flat_map(|_| rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap())
        .collect();
    got.sort();
    let mut want: Vec<PathBuf> = (0..COPIES)
        .map(|n| PathBuf::from(format!(r"D:\demos\{n}.dem")))
        .collect();
    want.sort();
    assert_eq!(got, want);
}

/// Senders that find every instance taken for well over a second, while
/// the running copy is held up handling an earlier request, still get
/// through instead of opening a window of their own (#2052).
#[cfg(windows)]
#[test]
fn a_sender_waits_out_a_server_held_up_for_over_a_second() {
    let pipe = pipe_name(
        Path::new(&format!("held-{}", std::process::id())),
        "open-files-test",
    );
    let (tx, rx) = std::sync::mpsc::channel();
    serve(pipe.clone(), move |files| {
        // The first request holds the server up for 1.5 s.
        if files == [PathBuf::from(r"D:\first.dem")] {
            std::thread::sleep(std::time::Duration::from_millis(1500));
        }
        let _ = tx.send(files);
    });
    assert!(forward_to_running(&pipe, &[PathBuf::from(r"D:\first.dem")]).is_ok());
    // One sender takes the instance kept ahead; the others find none.
    let senders: Vec<_> = (0..3)
        .map(|n| {
            let pipe = pipe.clone();
            std::thread::spawn(move || {
                forward_to_running(&pipe, &[PathBuf::from(format!(r"D:\later{n}.dem"))]).is_ok()
            })
        })
        .collect();
    for sender in senders {
        assert!(sender.join().unwrap(), "a sender gave up on a busy server");
    }
    for _ in 0..4 {
        rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
    }
}

/// A hundred senders released at the same moment against a server that
/// takes 10 ms per request: none is refused (#2052).
#[cfg(windows)]
#[test]
fn a_hundred_senders_at_once_all_get_through() {
    const SENDERS: usize = 100;
    let pipe = pipe_name(
        Path::new(&format!("hundred-{}", std::process::id())),
        "open-files-test",
    );
    let (tx, rx) = std::sync::mpsc::channel();
    serve(pipe.clone(), move |files| {
        std::thread::sleep(std::time::Duration::from_millis(10));
        let _ = tx.send(files);
    });
    let start = Arc::new(std::sync::Barrier::new(SENDERS));
    let senders: Vec<_> = (0..SENDERS)
        .map(|n| {
            let (pipe, start) = (pipe.clone(), Arc::clone(&start));
            std::thread::spawn(move || {
                start.wait();
                forward_to_running(&pipe, &[PathBuf::from(format!(r"D:\{n}.dem"))]).is_ok()
            })
        })
        .collect();
    let refused = senders
        .into_iter()
        .map(|s| s.join().unwrap())
        .filter(|accepted| !accepted)
        .count();
    assert_eq!(refused, 0, "{refused} of {SENDERS} senders were refused");
    for n in 0..SENDERS {
        rx.recv_timeout(std::time::Duration::from_secs(5))
            .unwrap_or_else(|_| panic!("request {n} never arrived"));
    }
}

/// A copy that found the pipe taken (a restart while the old copy is still
/// closing) serves it once the old copy lets go, so files opened later
/// still reach a window (#2051).
#[cfg(windows)]
#[test]
fn a_copy_that_found_the_pipe_taken_serves_it_once_free() {
    let pipe = pipe_name(
        Path::new(&format!("restart-{}", std::process::id())),
        "open-files-test",
    );
    let wide: Vec<u16> = pipe.encode_utf16().chain([0]).collect();
    let old_copy = make_pipe(&wide, PipeInstance::First).unwrap();
    let Launch::Alone(server) = claim_or_forward(&pipe, &[]) else {
        panic!("a bare launch beside a running copy took the pipe");
    };
    let (tx, rx) = std::sync::mpsc::channel();
    server.serve(
        || None,
        move |files| {
            let _ = tx.send(files);
        },
    );
    drop(old_copy);
    let file = [PathBuf::from(r"D:\later.dem")];
    let mut sent = false;
    for _ in 0..50 {
        if forward_to_running(&pipe, &file).is_ok() {
            sent = true;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    assert!(sent, "the new copy never took the pipe");
    let got = rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
    assert_eq!(got, file);
}

/// Opens `pipe` for writing, waiting while every instance is taken. A pipe
/// that isn't there fails at once: the server keeps an instance ahead (#1989),
/// so it is never gone between two clients.
#[cfg(windows)]
fn open_client(pipe: &str) -> std::fs::File {
    for _ in 0..100 {
        match std::fs::OpenOptions::new().write(true).open(pipe) {
            Ok(client) => return client,
            Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY) => {
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            Err(e) => panic!("could not open the pipe: {e}"),
        }
    }
    panic!("no pipe instance was ever free");
}

/// While one request is being read, the next sender finds an instance
/// already there (so it never opens a window of its own), and its request
/// is read afterwards, in order (#1989).
#[cfg(windows)]
#[test]
fn a_sender_during_a_read_finds_the_next_instance_and_is_read_after() {
    use std::io::Write;
    let pipe = pipe_name(
        Path::new(&format!("order-{}", std::process::id())),
        "open-files-test",
    );
    let (tx, rx) = std::sync::mpsc::channel();
    serve(pipe.clone(), move |files| {
        let _ = tx.send(files);
    });
    // The first client holds the server in its read.
    let mut first = open_client(&pipe);
    // Opening again succeeds only if the next instance was made before
    // that read began.
    let mut second = open_client(&pipe);
    second.write_all(b"open D:\\b.dem\n").unwrap();
    drop(second);
    first.write_all(b"open D:\\a.dem\n").unwrap();
    drop(first);
    let wait = std::time::Duration::from_secs(5);
    assert_eq!(rx.recv_timeout(wait).unwrap(), [PathBuf::from(r"D:\a.dem")]);
    assert_eq!(rx.recv_timeout(wait).unwrap(), [PathBuf::from(r"D:\b.dem")]);
}

/// Back-to-back senders against the real server: every sender is
/// accepted (none gives up and opens its own window) and every request
/// reaches `on_files` (#1989).
#[cfg(windows)]
#[test]
fn requests_sent_back_to_back_all_arrive() {
    const SENDS: usize = 50;
    let pipe = pipe_name(
        Path::new(&format!("burst-{}", std::process::id())),
        "open-files-test",
    );
    let (tx, rx) = std::sync::mpsc::channel();
    serve(pipe.clone(), move |files| {
        let _ = tx.send(files);
    });
    let file = [PathBuf::from(r"D:\Movies\a.dodstudio")];
    // No first try to wait for: `serve` made the pipe's first instance
    // before it returned (`claim_or_forward`), so every send counts.
    let mut accepted = 0;
    for _ in 0..SENDS {
        if forward_to_running(&pipe, &file).is_ok() {
            accepted += 1;
        }
    }
    assert_eq!(accepted, SENDS, "a sender was refused");
    for n in 0..accepted {
        rx.recv_timeout(std::time::Duration::from_secs(5))
            .unwrap_or_else(|_| panic!("request {n} of {accepted} never arrived"));
    }
}

/// A list a panicking thread left poisoned still keeps and hands out the
/// files pushed to it (#2079's review).
#[test]
fn a_poisoned_list_still_keeps_its_files() {
    let pending = PendingOpenFiles::new(&[PathBuf::from(r"D:\a.dem")]);
    let shared = pending.clone();
    let _ = std::thread::spawn(move || {
        let _guard = shared.0.write().unwrap();
        panic!("poisons the list on purpose");
    })
    .join();
    assert!(pending.0.is_poisoned());
    pending.push(&[PathBuf::from(r"D:\b.dem")]);
    assert_eq!(pending.take(), [r"D:\a.dem", r"D:\b.dem"]);
}

/// The name's first instance, held busy by a client of its own: the pipe
/// exists but has no instance free and no server making another.
#[cfg(windows)]
fn busy_pipe(name: &str) -> (std::os::windows::io::OwnedHandle, std::fs::File) {
    let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
    let holder = make_pipe(&wide, PipeInstance::First).unwrap();
    let client = open_client(name);
    (holder, client)
}

/// A client that connects and never writes is dropped after
/// [`READ_DEADLINE`], and the senders after it still reach `on_files`,
/// rather than one being lost and the next waiting out the timeout
/// (#2079's review).
#[cfg(windows)]
#[test]
fn a_silent_client_is_dropped_and_later_senders_get_through() {
    use std::io::Write;
    let pipe = pipe_name(
        Path::new(&format!("silent-{}", std::process::id())),
        "open-files-test",
    );
    let (tx, rx) = std::sync::mpsc::channel();
    serve(pipe.clone(), move |files| {
        let _ = tx.send(files);
    });
    let mut silent = open_client(&pipe);
    let started = std::time::Instant::now();
    let senders: Vec<_> = ["a", "b"]
        .into_iter()
        .map(|n| {
            let pipe = pipe.clone();
            let sender = std::thread::spawn(move || {
                forward_to_running(&pipe, &[PathBuf::from(format!(r"D:\{n}.dem"))])
            });
            // In order: the first takes the instance kept ahead, the
            // second finds every instance taken.
            std::thread::sleep(std::time::Duration::from_millis(100));
            sender
        })
        .collect();
    // The server alone spends READ_DEADLINE on the silent client: 3 s on
    // top of that leaves a loaded CI runner room (#2079 review round 2),
    // and is still well inside a sender's FORWARD_TIMEOUT wait.
    let bound = READ_DEADLINE + std::time::Duration::from_secs(3);
    let mut got: Vec<PathBuf> = (0..2)
        .flat_map(|_| {
            rx.recv_timeout(bound.saturating_sub(started.elapsed()))
                .unwrap_or_else(|_| panic!("a sender's file never arrived within {bound:?}"))
        })
        .collect();
    got.sort();
    assert_eq!(
        got,
        [PathBuf::from(r"D:\a.dem"), PathBuf::from(r"D:\b.dem")]
    );
    for sender in senders {
        assert_eq!(sender.join().unwrap(), Ok(()));
    }
    // The server let the silent client go: its write finds the pipe closed.
    assert!(silent.write_all(b"open D:\\late.dem\n").is_err());
}

/// A handover that fails says why: a pipe that stays busy times out after
/// the wait it was given, and a pipe nobody serves fails at once with
/// error 2 (#2079's review).
#[cfg(windows)]
#[test]
fn a_failed_handover_says_whether_it_timed_out_or_failed() {
    let pipe = pipe_name(
        Path::new(&format!("busy-{}", std::process::id())),
        "open-files-test",
    );
    let _busy = busy_pipe(&pipe);
    let files = [PathBuf::from(r"D:\a.dem")];
    let wait = std::time::Duration::from_millis(200);
    match forward_within(&pipe, &files, wait, ANSWER_WAIT) {
        Err(HandoverFailed::TimedOut { waited }) => {
            assert!(waited >= wait, "gave up after {waited:?}");
            assert!(waited < std::time::Duration::from_secs(2), "{waited:?}");
        }
        other => panic!("a busy pipe gave {other:?}"),
    }
    assert_eq!(
        forward_within(
            r"\\.\pipe\dodstudio-open-nobody-serves-this",
            &files,
            wait,
            ANSWER_WAIT
        ),
        Err(HandoverFailed::Failed(2))
    );
}

/// A copy whose handover fails because the copy holding the pipe closed
/// mid-handover takes the pipe itself, rather than opening a window that
/// later files never reach (#2079's review).
#[cfg(windows)]
#[test]
fn a_copy_whose_holder_closes_during_the_handover_takes_the_pipe() {
    let pipe = pipe_name(
        Path::new(&format!("closing-{}", std::process::id())),
        "open-files-test",
    );
    let holder = busy_pipe(&pipe);
    let started = std::time::Instant::now();
    let copy = {
        let pipe = pipe.clone();
        std::thread::spawn(
            move || match claim_or_forward(&pipe, &[PathBuf::from(r"D:\a.dem")]) {
                Launch::Serving(_) => "serving",
                Launch::Forwarded => "forwarded",
                Launch::Alone(_) => "alone",
                Launch::Beside(_) => "beside",
            },
        )
    };
    std::thread::sleep(std::time::Duration::from_millis(200));
    drop(holder);
    assert_eq!(copy.join().unwrap(), "serving");
    assert!(
        started.elapsed() < std::time::Duration::from_secs(3),
        "took {:?}",
        started.elapsed()
    );
}

/// Requests that come close together are logged as one line with their
/// counts once the pipe goes quiet, not one line each (#2079's review).
#[cfg(windows)]
#[test]
fn handed_over_files_are_logged_once_per_burst() {
    let (tally, requests) = std::sync::mpsc::channel();
    let (line_tx, lines) = std::sync::mpsc::channel();
    let logger = std::thread::spawn(move || {
        let quiet = std::time::Duration::from_millis(150);
        log_bursts(
            &requests,
            quiet,
            std::time::Duration::from_secs(60),
            |line| {
                let _ = line_tx.send(line);
            },
        );
    });
    for files in [1, 1, 2] {
        tally.send(files).unwrap();
    }
    let wait = std::time::Duration::from_secs(2);
    assert_eq!(
        lines.recv_timeout(wait).unwrap(),
        messages::open_with::files_arriving(1)
    );
    assert_eq!(
        lines.recv_timeout(wait).unwrap(),
        messages::open_with::files_handed_over(4, 3)
    );
    tally.send(1).unwrap();
    drop(tally);
    logger.join().unwrap();
    assert_eq!(
        lines.try_iter().collect::<Vec<_>>(),
        [
            messages::open_with::files_arriving(1),
            messages::open_with::files_handed_over(1, 1)
        ]
    );
}

/// A burst that never goes quiet is logged at its start and again once
/// it has run for the cap, before the requests stop (#2079 review round
/// 2).
#[cfg(windows)]
#[test]
fn a_burst_that_never_pauses_is_logged_while_it_runs() {
    let (tally, requests) = std::sync::mpsc::channel();
    let (line_tx, lines) = std::sync::mpsc::channel();
    let logger = std::thread::spawn(move || {
        let quiet = std::time::Duration::from_millis(150);
        log_bursts(
            &requests,
            quiet,
            std::time::Duration::from_millis(300),
            |line| {
                let _ = line_tx.send(line);
            },
        );
    });
    let first = std::time::Duration::from_secs(2);
    tally.send(1).unwrap();
    assert_eq!(
        lines.recv_timeout(first).unwrap(),
        messages::open_with::files_arriving(1)
    );
    // Every 50 ms for well over the cap, never quiet for 150 ms.
    let mut capped = None;
    for _ in 0..20 {
        std::thread::sleep(std::time::Duration::from_millis(50));
        tally.send(1).unwrap();
        if let Ok(line) = lines.try_recv() {
            capped = Some(line);
            break;
        }
    }
    let capped = capped.expect("no line came out while the burst ran");
    assert!(capped.contains("handed over by"), "{capped}");
    drop(tally);
    logger.join().unwrap();
}

/// A copy's request ends with the line that asks for an answer; an older
/// copy's request, and a path that happens to end in "end", don't (#2080).
#[test]
fn a_request_asks_for_an_answer_and_an_older_one_does_not() {
    let request = request_text(&[PathBuf::from(r"D:\demos\a.dem")]);
    assert_eq!(request, "open D:\\demos\\a.dem\nend\n");
    assert!(asks_for_answer(request.as_bytes()));
    assert!(!asks_for_answer(b"open D:\\demos\\a.dem\n"));
    assert!(!asks_for_answer(b"open D:\\demos\\end\n"));
    assert!(!asks_for_answer(b"open D:\\a.dem\nend"));
}

/// The running copy's log lines for files it did not take say how many
/// (#2080).
#[test]
fn files_not_taken_are_counted_in_the_log() {
    assert!(crate::messages::open_with::refused_while_closing(1).contains("offered 1 file while"));
    assert!(
        crate::messages::open_with::sender_stopped_waiting(2, 232)
            .contains("its 2 files (error 232)")
    );
}

/// A request that asks for an answer is read as soon as its last line is
/// in, while its sender still holds its end to hear back, not at the
/// deadline (#2080).
#[cfg(windows)]
#[test]
fn a_request_that_asks_for_an_answer_is_read_while_its_sender_waits() {
    let (pipe, _client) = held_client("asks", b"open D:\\a.dem\nend\n");
    let started = std::time::Instant::now();
    assert_eq!(
        read_request(
            &std::fs::File::from(pipe),
            std::time::Duration::from_secs(10)
        )
        .as_deref(),
        Ok(&b"open D:\\a.dem\nend\n"[..])
    );
    assert!(
        started.elapsed() < std::time::Duration::from_secs(2),
        "read only at the deadline, after {:?}",
        started.elapsed()
    );
}

/// A running copy that stops answering (frozen, #2080): a sender whose
/// request lands in the instance kept ahead hears nothing, so it opens its
/// files itself; once the copy wakes it drops that request rather than
/// open the files a second time, and later senders get through.
#[cfg(windows)]
#[test]
fn files_offered_to_a_frozen_copy_stay_with_the_sender_and_open_once() {
    let pipe = pipe_name(
        Path::new(&format!("frozen-{}", std::process::id())),
        "open-files-test",
    );
    let first = [PathBuf::from(r"D:\first.dem")];
    let (tx, rx) = std::sync::mpsc::channel();
    let (thaw, frozen) = std::sync::mpsc::channel::<()>();
    serve(pipe.clone(), move |files| {
        if files == [PathBuf::from(r"D:\first.dem")] {
            let _ = frozen.recv();
        }
        let _ = tx.send(files);
    });
    // Taken at once: the answer comes before the files are handled, and
    // handling them then freezes the server.
    assert_eq!(
        forward_within(&pipe, &first, FORWARD_TIMEOUT, ANSWER_WAIT),
        Ok(())
    );
    let wait = std::time::Duration::from_millis(300);
    match forward_within(&pipe, &[PathBuf::from(r"D:\b.dem")], FORWARD_TIMEOUT, wait) {
        Err(HandoverFailed::Unanswered { waited }) => assert!(waited >= wait, "{waited:?}"),
        other => panic!("a sender to a frozen copy gave {other:?}"),
    }
    thaw.send(()).unwrap();
    let five = std::time::Duration::from_secs(5);
    assert_eq!(rx.recv_timeout(five).unwrap(), first);
    let later = [PathBuf::from(r"D:\c.dem")];
    assert_eq!(forward_to_running(&pipe, &later), Ok(()));
    // b.dem's copy opened it; the woken copy never passes it on.
    assert_eq!(rx.recv_timeout(five).unwrap(), later);
    assert!(
        rx.recv_timeout(std::time::Duration::from_millis(300))
            .is_err()
    );
}

/// A closing copy takes nothing: the sender hears the pipe let go at once,
/// without waiting out the answer, and a copy started with files opens a
/// window of its own (#2080).
#[cfg(windows)]
#[test]
fn a_closing_copy_takes_nothing_and_the_sender_opens_its_files() {
    let pipe = pipe_name(
        Path::new(&format!("closing-copy-{}", std::process::id())),
        "open-files-test",
    );
    let Launch::Serving(server) = claim_or_forward(&pipe, &[]) else {
        panic!("the test's pipe was already taken");
    };
    let (tx, rx) = std::sync::mpsc::channel();
    server.serve(
        || Some(Refusal::Closing),
        move |files| {
            let _ = tx.send(files);
        },
    );
    let files = [PathBuf::from(r"D:\a.dem")];
    let started = std::time::Instant::now();
    assert_eq!(
        forward_within(&pipe, &files, FORWARD_TIMEOUT, ANSWER_WAIT),
        Err(HandoverFailed::NotTaken)
    );
    assert!(
        started.elapsed() < ANSWER_WAIT,
        "waited {:?} for an answer from a copy that had let go",
        started.elapsed()
    );
    assert!(matches!(claim_or_forward(&pipe, &files), Launch::Beside(_)));
    assert!(
        rx.recv_timeout(std::time::Duration::from_millis(300))
            .is_err()
    );
}

/// A newer copy beside an older running one, whose pipe takes writes only
/// and never answers: the newer copy can't tell whether the older one will
/// open its files (it may be closing), so it keeps them and opens a window
/// of its own rather than risk losing them (#2080).
#[cfg(windows)]
#[test]
fn a_newer_copy_keeps_its_files_from_an_older_running_copy() {
    use std::os::windows::io::{FromRawHandle, OwnedHandle};
    // The pipe as copies before #2080 made it: inbound only.
    const OLDER_COPY_ACCESS: u32 = 0x1;
    let pipe = pipe_name(
        Path::new(&format!("older-{}", std::process::id())),
        "open-files-test",
    );
    let wide: Vec<u16> = pipe.encode_utf16().chain([0]).collect();
    // Safety: a NUL-terminated name; no other pointers.
    let raw = unsafe {
        CreateNamedPipeW(
            wide.as_ptr(),
            OLDER_COPY_ACCESS | FILE_FLAG_FIRST_PIPE_INSTANCE,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            PIPE_UNLIMITED_INSTANCES,
            0,
            64 * 1024,
            0,
            std::ptr::null_mut(),
        )
    };
    assert_ne!(raw, INVALID_HANDLE_VALUE);
    // Safety: a pipe handle nothing else owns.
    let _older = unsafe { OwnedHandle::from_raw_handle(raw) };
    let files = [PathBuf::from(r"D:\a.dem")];
    let wait = std::time::Duration::from_millis(200);
    assert_eq!(
        forward_within(&pipe, &files, wait, wait),
        Err(HandoverFailed::Failed(5))
    );
    assert!(matches!(claim_or_forward(&pipe, &files), Launch::Beside(_)));
}

/// The window thread's ping (#2080's review): a thread that runs the
/// callback answers; one that never runs it is no answer once the wait is
/// out, and one that drops it unrun is no answer at once.
#[test]
fn a_thread_that_runs_the_ping_responds() {
    let wait = std::time::Duration::from_secs(5);
    assert!(responds_within(
        |reply| {
            std::thread::spawn(reply);
        },
        wait
    ));
}

#[test]
fn a_ping_never_run_is_no_answer_once_the_wait_is_out() {
    let held = std::sync::Mutex::new(Vec::new());
    let wait = std::time::Duration::from_millis(200);
    let started = std::time::Instant::now();
    assert!(!responds_within(
        |reply| held.lock().unwrap().push(reply),
        wait
    ));
    assert!(started.elapsed() >= wait, "{:?}", started.elapsed());
}

#[test]
fn a_ping_dropped_unrun_is_no_answer_at_once() {
    let started = std::time::Instant::now();
    assert!(!responds_within(drop, std::time::Duration::from_secs(5)));
    assert!(
        started.elapsed() < std::time::Duration::from_secs(1),
        "{:?}",
        started.elapsed()
    );
}

/// A copy whose window does not answer its ping takes nothing: the sender
/// hears the pipe let go and opens its files itself, as from a closing copy
/// (#2080's review).
#[cfg(windows)]
#[test]
fn a_copy_whose_window_does_not_answer_takes_nothing() {
    let pipe = pipe_name(
        Path::new(&format!("hung-window-{}", std::process::id())),
        "open-files-test",
    );
    let Launch::Serving(server) = claim_or_forward(&pipe, &[]) else {
        panic!("the test's pipe was already taken");
    };
    let held = std::sync::Mutex::new(Vec::new());
    let (tx, rx) = std::sync::mpsc::channel();
    server.serve(
        move || {
            let hung = |reply| held.lock().unwrap().push(reply);
            (!responds_within(hung, std::time::Duration::from_millis(200)))
                .then_some(Refusal::NotResponding)
        },
        move |files| {
            let _ = tx.send(files);
        },
    );
    assert_eq!(
        forward_within(
            &pipe,
            &[PathBuf::from(r"D:\a.dem")],
            FORWARD_TIMEOUT,
            ANSWER_WAIT
        ),
        Err(HandoverFailed::NotTaken)
    );
    assert!(
        rx.recv_timeout(std::time::Duration::from_millis(300))
            .is_err()
    );
}

/// Studio that has decided to close or restart, while its window is still
/// there, takes nothing (#2080's review). The flag and the decision
/// (`closing_now`): calling `studio_is_closing` or `refusal` here would link
/// Tauri's window code into the test exe, which then can't start without the
/// app's manifest (comctl32's TaskDialogIndirect).
#[test]
fn a_copy_that_stopped_taking_files_is_closing() {
    stop_taking_open_files();
    assert!(stopped_taking_files());
    fn unasked() -> bool {
        panic!("the window is looked up only when the rest says no")
    }
    assert!(closing_now(stopped_taking_files(), false, unasked));
    assert!(closing_now(false, true, unasked));
    assert!(closing_now(false, false, || true));
    assert!(!closing_now(false, false, || false));
    // A close that left Studio open takes files again (#2012).
    take_open_files_again();
    assert!(!stopped_taking_files());
}

/// The pipe's first instance and a client that has sent a whole request and
/// holds its end, opened to read the answer as a sender does.
#[cfg(windows)]
fn waiting_sender(tag: &str) -> (std::fs::File, std::fs::File) {
    use std::io::Write;
    let name = pipe_name(
        Path::new(&format!("{tag}-{}", std::process::id())),
        "open-files-test",
    );
    let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
    let pipe = make_pipe(&wide, PipeInstance::First).unwrap();
    let mut client = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(&name)
        .unwrap();
    client.write_all(b"open D:\\a.dem\nend\n").unwrap();
    assert_eq!(wait_for_client(&pipe), Ok(()));
    let pipe = std::fs::File::from(pipe);
    let read = read_request(&pipe, std::time::Duration::from_secs(2));
    assert_eq!(read.as_deref(), Ok(&b"open D:\\a.dem\nend\n"[..]));
    (pipe, client)
}

/// A sender that closes its end without reading the answer (it gave up a
/// moment before): the files are not taken, so they open once, in the
/// sender's window (#2080's review).
#[cfg(windows)]
#[test]
fn an_answer_the_sender_never_read_takes_nothing() {
    let (pipe, client) = waiting_sender("unread");
    let closer = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(200));
        drop(client);
    });
    assert!(!answer_taken(&pipe, 1, &|| None));
    closer.join().unwrap();
}

/// The control: a sender that reads the answer has its files taken.
#[cfg(windows)]
#[test]
fn an_answer_the_sender_read_takes_the_files() {
    use std::io::Read;
    let (pipe, mut client) = waiting_sender("read");
    let reader = std::thread::spawn(move || {
        let mut answer = [0u8];
        client.read_exact(&mut answer).unwrap();
        answer[0]
    });
    assert!(answer_taken(&pipe, 1, &|| None));
    assert_eq!(reader.join().unwrap(), TAKEN);
}

/// A sender that holds its end and never reads (frozen) can't hold the
/// serving thread past the wait.
#[cfg(windows)]
#[test]
fn a_sender_that_never_reads_the_answer_is_let_go() {
    use std::io::Write;
    let (mut pipe, client) = waiting_sender("never-reads");
    // Should the cancel not work, the flush ends when this lets go, and the
    // test fails on the time and the code rather than hang.
    let backstop = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(3));
        drop(client);
    });
    pipe.write_all(&[TAKEN]).unwrap();
    let wait = std::time::Duration::from_millis(300);
    let started = std::time::Instant::now();
    let flushed = flush_within(&pipe, wait);
    let took = started.elapsed();
    assert_eq!(flushed, Err(995), "after {took:?}");
    assert!(
        took >= wait && took < std::time::Duration::from_secs(3),
        "{took:?}"
    );
    backstop.join().unwrap();
}

/// A sender not run again until after the wait (a PC under heavy load) finds
/// the answer thrown away, so it opens its files itself rather than read a
/// `TAKEN` the running copy gave up on and dropped the files for (#2080's
/// review, round 2).
#[cfg(windows)]
#[test]
fn an_answer_given_up_on_is_not_heard_later() {
    use std::io::Read;
    let (pipe, client) = waiting_sender("given-up");
    // Should the cancel not work, this reads the answer at 3 s, and the test
    // fails on the result rather than hang.
    let mut late = client.try_clone().unwrap();
    let (stop, stopped) = std::sync::mpsc::channel::<()>();
    let backstop = std::thread::spawn(move || {
        let waited = stopped.recv_timeout(std::time::Duration::from_secs(3));
        if waited == Err(std::sync::mpsc::RecvTimeoutError::Timeout) {
            let _ = late.read(&mut [0u8]);
        }
    });
    let heard = heard_within(&pipe, std::time::Duration::from_millis(300));
    stop.send(()).unwrap();
    backstop.join().unwrap();
    assert_eq!(heard, Err(995));
    assert_eq!(
        wait_for_answer(&client, std::time::Duration::from_millis(100)),
        Err(HandoverFailed::NotTaken)
    );
}

/// Opens the pipe `name` to read and write as this user one integrity level
/// down: medium when the tests run elevated (high), as a non-elevated copy
/// beside an elevated Studio is, else low. The Windows error, or 0 when it
/// opened, and whether the tests run elevated.
#[cfg(windows)]
fn open_error_one_level_down(name: &str) -> (i32, bool) {
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::Security::{
        CreateWellKnownSid, DuplicateTokenEx, GetLengthSid, GetSidSubAuthority,
        GetSidSubAuthorityCount, GetTokenInformation, ImpersonateLoggedOnUser, RevertToSelf,
        SECURITY_MAX_SID_SIZE, SID_AND_ATTRIBUTES, SecurityImpersonation, SetTokenInformation,
        TOKEN_ADJUST_DEFAULT, TOKEN_DUPLICATE, TOKEN_IMPERSONATE, TOKEN_MANDATORY_LABEL,
        TOKEN_QUERY, TokenImpersonation, TokenIntegrityLevel, WinLowLabelSid, WinMediumLabelSid,
    };
    use windows_sys::Win32::System::SystemServices::{
        SE_GROUP_INTEGRITY, SECURITY_MANDATORY_HIGH_RID,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    // Safety: each call writes only into the buffers given, sized as asked;
    // the impersonation ends before anything else runs on this thread.
    unsafe {
        let mut token: HANDLE = std::ptr::null_mut();
        assert_ne!(
            OpenProcessToken(
                GetCurrentProcess(),
                TOKEN_QUERY | TOKEN_DUPLICATE,
                &mut token
            ),
            0
        );
        let mut size = 0u32;
        GetTokenInformation(
            token,
            TokenIntegrityLevel,
            std::ptr::null_mut(),
            0,
            &mut size,
        );
        let mut own = vec![0u64; (size as usize).div_ceil(8)];
        assert_ne!(
            GetTokenInformation(
                token,
                TokenIntegrityLevel,
                own.as_mut_ptr().cast(),
                size,
                &mut size
            ),
            0
        );
        let own_sid = (*own.as_ptr().cast::<TOKEN_MANDATORY_LABEL>()).Label.Sid;
        let rid = *GetSidSubAuthority(own_sid, u32::from(*GetSidSubAuthorityCount(own_sid)) - 1);
        let elevated = rid >= SECURITY_MANDATORY_HIGH_RID as u32;
        let mut lower = vec![0u64; (SECURITY_MAX_SID_SIZE as usize).div_ceil(8)];
        let mut lower_size = SECURITY_MAX_SID_SIZE;
        let kind = if elevated {
            WinMediumLabelSid
        } else {
            WinLowLabelSid
        };
        assert_ne!(
            CreateWellKnownSid(
                kind,
                std::ptr::null_mut(),
                lower.as_mut_ptr().cast(),
                &mut lower_size
            ),
            0
        );
        let mut down: HANDLE = std::ptr::null_mut();
        let access = TOKEN_QUERY | TOKEN_IMPERSONATE | TOKEN_ADJUST_DEFAULT;
        let duplicated = DuplicateTokenEx(
            token,
            access,
            std::ptr::null(),
            SecurityImpersonation,
            TokenImpersonation,
            &mut down,
        );
        CloseHandle(token);
        assert_ne!(duplicated, 0);
        let label = TOKEN_MANDATORY_LABEL {
            Label: SID_AND_ATTRIBUTES {
                Sid: lower.as_mut_ptr().cast(),
                Attributes: SE_GROUP_INTEGRITY as u32,
            },
        };
        let label_size =
            std::mem::size_of::<TOKEN_MANDATORY_LABEL>() as u32 + GetLengthSid(label.Label.Sid);
        assert_ne!(
            SetTokenInformation(
                down,
                TokenIntegrityLevel,
                (&raw const label).cast(),
                label_size
            ),
            0
        );
        assert_ne!(ImpersonateLoggedOnUser(down), 0);
        let opened = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(name);
        assert_ne!(RevertToSelf(), 0);
        CloseHandle(down);
        let code = match opened {
            Ok(_) => 0,
            Err(e) => e.raw_os_error().unwrap_or(-1),
        };
        (code, elevated)
    }
}

/// A copy one integrity level below Studio can't hand it files: a
/// non-elevated copy keeps its files from an elevated Studio and opens its
/// own window, as with the default descriptor before #2080 (#2080's review,
/// round 2). Elevated, the control shows the label is what refuses it: a
/// pipe with the default descriptor lets the same open in.
#[cfg(windows)]
#[test]
fn a_copy_at_a_lower_integrity_level_cannot_open_the_pipe() {
    use std::os::windows::io::{FromRawHandle, OwnedHandle};
    let name = pipe_name(
        Path::new(&format!("labelled-{}", std::process::id())),
        "open-files-test",
    );
    let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
    let _pipe = make_pipe(&wide, PipeInstance::First).unwrap();
    let (refused, elevated) = open_error_one_level_down(&name);
    assert_eq!(refused, 5);

    let default = pipe_name(
        Path::new(&format!("unlabelled-{}", std::process::id())),
        "open-files-test",
    );
    let wide: Vec<u16> = default.encode_utf16().chain([0]).collect();
    // Safety: a NUL-terminated name; no other pointers.
    let raw = unsafe {
        CreateNamedPipeW(
            wide.as_ptr(),
            PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            PIPE_UNLIMITED_INSTANCES,
            0,
            0,
            0,
            std::ptr::null_mut(),
        )
    };
    assert_ne!(raw, INVALID_HANDLE_VALUE);
    // Safety: a pipe handle nothing else owns.
    let _default = unsafe { OwnedHandle::from_raw_handle(raw) };
    let (control, _) = open_error_one_level_down(&default);
    if elevated {
        assert_eq!(control, 0, "the default descriptor lets a medium copy in");
    } else {
        // Not elevated, an unlabelled pipe is medium already and refuses a
        // low copy too: the label changes nothing here.
        eprintln!("not elevated: the label's control does not apply");
    }
}

/// Opens the pipe `name` to read as the anonymous logon, an identity other
/// than the user's: the Windows error, or 0 when it opened.
#[cfg(windows)]
fn open_error_as_anonymous(name: &str) -> i32 {
    use windows_sys::Win32::Security::{ImpersonateAnonymousToken, RevertToSelf};
    use windows_sys::Win32::System::Threading::GetCurrentThread;
    // Safety: no pointers; the impersonation ends before anything else runs
    // on this thread.
    unsafe { assert_ne!(ImpersonateAnonymousToken(GetCurrentThread()), 0) };
    let opened = std::fs::OpenOptions::new().read(true).open(name);
    // Safety: no pointers.
    unsafe { assert_ne!(RevertToSelf(), 0) };
    match opened {
        Ok(_) => 0,
        Err(e) => e.raw_os_error().unwrap_or(-1),
    }
}

/// Another account can't connect to the pipe, though it is duplex now; the
/// user's own copies still can (#2080's review, like the hook's pipes, #478).
#[cfg(windows)]
#[test]
fn another_account_cannot_open_the_pipe() {
    use std::os::windows::io::{FromRawHandle, OwnedHandle};
    let name = pipe_name(
        Path::new(&format!("owner-only-{}", std::process::id())),
        "open-files-test",
    );
    let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
    let _pipe = make_pipe(&wide, PipeInstance::First).unwrap();
    assert_eq!(open_error_as_anonymous(&name), 5);
    std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(&name)
        .expect("the user's own read-write open");

    // The control: the same open succeeds on a duplex pipe with the default
    // descriptor.
    let default = pipe_name(
        Path::new(&format!("default-dacl-{}", std::process::id())),
        "open-files-test",
    );
    let wide: Vec<u16> = default.encode_utf16().chain([0]).collect();
    // Safety: a NUL-terminated name; no other pointers.
    let raw = unsafe {
        CreateNamedPipeW(
            wide.as_ptr(),
            PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            PIPE_UNLIMITED_INSTANCES,
            0,
            0,
            0,
            std::ptr::null_mut(),
        )
    };
    assert_ne!(raw, INVALID_HANDLE_VALUE);
    // Safety: a pipe handle nothing else owns.
    let _default = unsafe { OwnedHandle::from_raw_handle(raw) };
    assert_eq!(open_error_as_anonymous(&default), 0);
}

/// A window opened beside another copy's says so once (#2080): a page that
/// reloads, or any other window, has nothing to say.
#[cfg(windows)]
#[test]
fn a_window_opened_beside_another_says_so_once() {
    let beside = OpenedBeside::default();
    assert!(!beside.take());
    beside.set();
    assert!(beside.take());
    assert!(!beside.take());
}

/// A copy whose pipe can't be made at all has no other copy to tell of, so
/// its window says nothing (#2080).
#[cfg(windows)]
#[test]
fn a_copy_that_cannot_make_a_pipe_is_alone() {
    let not_a_pipe = format!("not-a-pipe-{}", std::process::id());
    let files = [PathBuf::from(r"D:\a.dem")];
    assert!(matches!(
        claim_or_forward(&not_a_pipe, &files),
        Launch::Alone(_)
    ));
}

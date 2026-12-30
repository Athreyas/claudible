//! Model download manager tests against a local tiny_http server only.
use claudible::models::{
    ensure_with, is_installed, DiskSpace, Options, PinnedFile, RealDisk, PINNED,
};
use claudible::paths::Paths;
use sha2::{Digest, Sha256};
use std::io::Cursor;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tiny_http::{Header, Request, Response, Server, StatusCode};

type Handler = Box<dyn Fn(Request) + Send + 'static>;

#[derive(Clone, Debug)]
struct Seen {
    url: String,
    range: Option<String>,
}

struct Srv {
    server: Arc<Server>,
    seen: Arc<Mutex<Vec<Seen>>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Srv {
    fn start(handler: Handler) -> Srv {
        let server = Arc::new(Server::http("127.0.0.1:0").unwrap());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let (s2, seen2) = (server.clone(), seen.clone());
        let thread = std::thread::spawn(move || {
            for req in s2.incoming_requests() {
                let range = req
                    .headers()
                    .iter()
                    .find(|h| h.field.equiv("Range"))
                    .map(|h| h.value.to_string());
                seen2.lock().unwrap().push(Seen {
                    url: req.url().to_string(),
                    range,
                });
                handler(req);
            }
        });
        Srv {
            server,
            seen,
            thread: Some(thread),
        }
    }
    fn base(&self) -> String {
        format!("http://{}", self.server.server_addr().to_ip().unwrap())
    }
    fn seen(&self) -> Vec<Seen> {
        self.seen.lock().unwrap().clone()
    }
}

impl Drop for Srv {
    fn drop(&mut self) {
        self.server.unblock();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn payload(n: usize, salt: u8) -> Vec<u8> {
    (0..n)
        .map(|i| (i as u8).wrapping_mul(31).wrapping_add(salt))
        .collect()
}

fn sha(data: &[u8]) -> String {
    Sha256::digest(data)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn pin(name: &'static str, data: &[u8]) -> PinnedFile {
    PinnedFile {
        name,
        bytes: data.len() as u64,
        sha256: Box::leak(sha(data).into_boxed_str()),
        url_path: name,
    }
}

struct Fixture {
    _dir: tempfile::TempDir,
    paths: Paths,
    a: Vec<u8>,
    b: Vec<u8>,
    table: [PinnedFile; 2],
}

fn fixture() -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::under(dir.path());
    let a = payload(300_000, 1);
    let b = payload(90_000, 2);
    let table = [pin("tiny-model.bin", &a), pin("tiny-voices.bin", &b)];
    Fixture {
        _dir: dir,
        paths,
        a,
        b,
        table,
    }
}

/// Serves each file in full; honours Range with 206.
fn serving(f: &Fixture) -> Handler {
    let (a, b) = (f.a.clone(), f.b.clone());
    Box::new(move |req| {
        let data = if req.url().ends_with("tiny-model.bin") {
            &a
        } else {
            &b
        };
        let range = req
            .headers()
            .iter()
            .find(|h| h.field.equiv("Range"))
            .map(|h| h.value.to_string());
        if let Some(start) = range
            .as_deref()
            .and_then(|r| r.strip_prefix("bytes="))
            .and_then(|r| r.strip_suffix('-'))
            .and_then(|n| n.parse::<usize>().ok())
        {
            let rest = data[start..].to_vec();
            let cr = format!("bytes {start}-{}/{}", data.len() - 1, data.len());
            let hdr = Header::from_bytes("Content-Range", cr).unwrap();
            let len = rest.len();
            let _ = req.respond(Response::new(
                StatusCode(206),
                vec![hdr],
                Cursor::new(rest),
                Some(len),
                None,
            ));
        } else {
            let _ = req.respond(Response::from_data(data.clone()));
        }
    })
}

struct Free(Option<u64>);
impl DiskSpace for Free {
    fn free_bytes(&self, _dir: &Path) -> Option<u64> {
        self.0
    }
}

fn opts() -> Options {
    Options {
        connect_timeout: Duration::from_secs(2),
        read_timeout: Duration::from_secs(2),
    }
}

fn run(f: &Fixture, base: &str) -> claudible::Result<claudible::models::ModelFiles> {
    ensure_with(&f.paths, base, &f.table, &RealDisk, &opts(), &mut |_, _| {})
}

fn assert_what_why_fix(e: &claudible::ClaudibleError) {
    assert!(
        !e.what.is_empty() && !e.why.is_empty() && !e.fix.is_empty(),
        "{e:?}"
    );
}

#[test]
fn downloads_and_verifies_hash() {
    let f = fixture();
    let srv = Srv::start(serving(&f));
    let m = run(&f, &srv.base()).unwrap();
    assert_eq!(std::fs::read(&m.model).unwrap(), f.a);
    assert_eq!(std::fs::read(&m.voices).unwrap(), f.b);
    let names: Vec<_> = std::fs::read_dir(&f.paths.models_dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
        .collect();
    assert!(!names.iter().any(|n| n.ends_with(".part")), "{names:?}");
    use std::os::unix::fs::PermissionsExt;
    let mode = std::fs::metadata(&f.paths.models_dir)
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o700);
}

#[test]
fn resumes_from_partial_file_with_range() {
    let f = fixture();
    std::fs::create_dir_all(&f.paths.models_dir).unwrap();
    std::fs::write(
        f.paths.models_dir.join("tiny-model.bin.part"),
        &f.a[..100_000],
    )
    .unwrap();
    let srv = Srv::start(serving(&f));
    let m = run(&f, &srv.base()).unwrap();
    assert_eq!(std::fs::read(&m.model).unwrap(), f.a);
    let seen = srv.seen();
    assert_eq!(seen[0].range.as_deref(), Some("bytes=100000-"));
}

#[test]
fn hash_mismatch_deletes_file_and_errors_with_fix() {
    let f = fixture();
    let mut bad = f.a.clone();
    bad[10] ^= 0xff;
    let srv = Srv::start(Box::new(move |req| {
        let _ = req.respond(Response::from_data(bad.clone()));
    }));
    let e = run(&f, &srv.base()).unwrap_err();
    assert_what_why_fix(&e);
    assert!(e.what.contains("failed verification"));
    assert!(e.why.contains(f.table[0].sha256));
    assert!(e.fix.contains("claudible kokoro install"));
    assert!(!f.paths.models_dir.join("tiny-model.bin").exists());
    assert!(!f.paths.models_dir.join("tiny-model.bin.part").exists());
}

#[test]
fn server_error_reports_what_why_fix() {
    for code in [500u16, 404] {
        let f = fixture();
        let srv = Srv::start(Box::new(move |req| {
            let _ = req.respond(Response::from_string("nope").with_status_code(code));
        }));
        let e = run(&f, &srv.base()).unwrap_err();
        assert_what_why_fix(&e);
        assert!(e.what.contains(&code.to_string()), "{e:?}");
        assert!(e.why.contains("tiny-model.bin"), "{e:?}");
        assert!(!f.paths.models_dir.join("tiny-model.bin").exists());
    }
}

#[test]
fn disk_full_reports_fix() {
    let f = fixture();
    let srv = Srv::start(serving(&f));
    let e = ensure_with(
        &f.paths,
        &srv.base(),
        &f.table,
        &Free(Some(1024)),
        &opts(),
        &mut |_, _| {},
    )
    .unwrap_err();
    assert_what_why_fix(&e);
    assert!(e.what.contains("disk space"));
    assert!(e.why.contains("MiB"));
    assert!(srv.seen().is_empty(), "no request may be made");
}

#[test]
fn already_installed_is_noop() {
    let f = fixture();
    std::fs::create_dir_all(&f.paths.models_dir).unwrap();
    std::fs::write(f.paths.models_dir.join("tiny-model.bin"), &f.a).unwrap();
    std::fs::write(f.paths.models_dir.join("tiny-voices.bin"), &f.b).unwrap();
    let srv = Srv::start(serving(&f));
    let mut last = (0, 0);
    ensure_with(
        &f.paths,
        &srv.base(),
        &f.table,
        &Free(Some(0)),
        &opts(),
        &mut |d, t| last = (d, t),
    )
    .unwrap();
    assert!(srv.seen().is_empty());
    assert_eq!(last.0, last.1);
}

#[test]
fn progress_callback_is_monotonic() {
    let f = fixture();
    let srv = Srv::start(serving(&f));
    let mut calls: Vec<(u64, u64)> = Vec::new();
    ensure_with(
        &f.paths,
        &srv.base(),
        &f.table,
        &RealDisk,
        &opts(),
        &mut |d, t| calls.push((d, t)),
    )
    .unwrap();
    let total = (f.a.len() + f.b.len()) as u64;
    assert!(calls.len() > 3);
    assert!(calls.iter().all(|c| c.1 == total));
    assert!(calls.windows(2).all(|w| w[0].0 <= w[1].0));
    assert_eq!(calls.last().unwrap().0, total);
}

#[test]
fn server_without_range_support_restarts_download() {
    let f = fixture();
    std::fs::create_dir_all(&f.paths.models_dir).unwrap();
    std::fs::write(
        f.paths.models_dir.join("tiny-model.bin.part"),
        &f.a[..50_000],
    )
    .unwrap();
    let (a, b) = (f.a.clone(), f.b.clone());
    let srv = Srv::start(Box::new(move |req| {
        let d = if req.url().ends_with("tiny-model.bin") {
            &a
        } else {
            &b
        };
        let _ = req.respond(Response::from_data(d.clone()));
    }));
    let mut calls = Vec::new();
    let m = ensure_with(
        &f.paths,
        &srv.base(),
        &f.table,
        &RealDisk,
        &opts(),
        &mut |d, t| calls.push((d, t)),
    )
    .unwrap();
    assert_eq!(std::fs::read(&m.model).unwrap(), f.a);
    assert!(srv.seen()[0].range.is_some());
    assert!(calls.windows(2).all(|w| w[0].0 <= w[1].0));
}

#[test]
fn redirect_is_followed() {
    let f = fixture();
    let (a, b) = (f.a.clone(), f.b.clone());
    let srv = Srv::start(Box::new(move |req| {
        let url = req.url().to_string();
        if let Some(rest) = url.strip_prefix("/final") {
            let d = if rest.ends_with("tiny-model.bin") {
                &a
            } else {
                &b
            };
            let _ = req.respond(Response::from_data(d.clone()));
        } else {
            let loc = Header::from_bytes("Location", format!("/final{url}")).unwrap();
            let _ = req.respond(Response::empty(302).with_header(loc));
        }
    }));
    let m = run(&f, &srv.base()).unwrap();
    assert_eq!(std::fs::read(&m.voices).unwrap(), f.b);
    assert!(srv.seen().iter().any(|s| s.url.starts_with("/final")));
}

#[test]
fn corrupted_part_prefix_fails_verification_then_clean_retry_succeeds() {
    let f = fixture();
    std::fs::create_dir_all(&f.paths.models_dir).unwrap();
    let mut junk = f.a[..80_000].to_vec();
    junk[5] ^= 0xff;
    let part = f.paths.models_dir.join("tiny-model.bin.part");
    std::fs::write(&part, junk).unwrap();
    let srv = Srv::start(serving(&f));
    let e = run(&f, &srv.base()).unwrap_err();
    assert_what_why_fix(&e);
    assert!(e.what.contains("failed verification"));
    assert!(!part.exists());
    let m = run(&f, &srv.base()).unwrap();
    assert_eq!(std::fs::read(&m.model).unwrap(), f.a);
}

#[test]
fn is_installed_requires_exact_sizes() {
    let d = tempfile::tempdir().unwrap();
    let p = Paths::under(d.path());
    assert!(!is_installed(&p));
    std::fs::create_dir_all(&p.models_dir).unwrap();
    for f in &PINNED {
        let file = std::fs::File::create(p.models_dir.join(f.name)).unwrap();
        file.set_len(f.bytes - 1).unwrap(); // sparse, one byte short
    }
    assert!(!is_installed(&p));
    for f in &PINNED {
        let file = std::fs::OpenOptions::new()
            .write(true)
            .open(p.models_dir.join(f.name))
            .unwrap();
        file.set_len(f.bytes).unwrap();
    }
    assert!(is_installed(&p));
    std::fs::remove_file(p.models_dir.join(PINNED[1].name)).unwrap();
    assert!(!is_installed(&p));
}

#[test]
fn connection_refused_reports_what_why_fix() {
    let f = fixture();
    let port = {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        l.local_addr().unwrap().port()
    };
    let e = run(&f, &format!("http://127.0.0.1:{port}")).unwrap_err();
    assert_what_why_fix(&e);
    assert!(e.fix.contains("proxy") && e.fix.contains("github.com"));
}

fn short_opts() -> Options {
    Options {
        connect_timeout: Duration::from_millis(500),
        read_timeout: Duration::from_millis(500),
    }
}

/// Raw server: accepts one connection, reads the request head, writes
/// `reply`, then holds the socket open until told to stop.
fn raw_server(
    reply: Vec<u8>,
) -> (
    String,
    std::sync::mpsc::Sender<()>,
    std::thread::JoinHandle<()>,
) {
    use std::io::{Read, Write};
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", l.local_addr().unwrap());
    let (tx, rx) = std::sync::mpsc::channel::<()>();
    let h = std::thread::spawn(move || {
        let (mut c, _) = l.accept().unwrap();
        let mut head = Vec::new();
        let mut b = [0u8; 1];
        while !head.ends_with(b"\r\n\r\n") {
            if c.read(&mut b).unwrap_or(0) == 0 {
                break;
            }
            head.push(b[0]);
        }
        let _ = c.write_all(&reply);
        let _ = c.flush();
        let _ = rx.recv(); // hold the socket open until the test is done
    });
    (base, tx, h)
}

#[test]
fn stalled_server_times_out() {
    let f = fixture();
    let (base, done, h) = raw_server(Vec::new());
    let t = Instant::now();
    let e = ensure_with(
        &f.paths,
        &base,
        &f.table,
        &RealDisk,
        &short_opts(),
        &mut |_, _| {},
    )
    .unwrap_err();
    let took = t.elapsed();
    drop(done);
    h.join().unwrap();
    assert!(
        took >= Duration::from_millis(400),
        "returned too early: {took:?}"
    );
    assert!(took < Duration::from_secs(2), "{took:?}");
    assert_what_why_fix(&e);
    assert!(e.why.contains("no data received"), "{e:?}");
}

#[test]
fn stalled_mid_body_times_out() {
    let f = fixture();
    let sent = &f.a[..40_000];
    let mut reply =
        format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", f.a.len()).into_bytes();
    reply.extend_from_slice(sent);
    let (base, done, h) = raw_server(reply);
    let t = Instant::now();
    let e = ensure_with(
        &f.paths,
        &base,
        &f.table,
        &RealDisk,
        &short_opts(),
        &mut |_, _| {},
    )
    .unwrap_err();
    let took = t.elapsed();
    drop(done);
    h.join().unwrap();
    assert!(
        took >= Duration::from_millis(400),
        "returned too early: {took:?}"
    );
    assert!(took < Duration::from_secs(2), "{took:?}");
    assert_what_why_fix(&e);
    assert!(e.why.contains("no data received"), "{e:?}");
    let part = f.paths.models_dir.join("tiny-model.bin.part");
    assert_eq!(std::fs::read(&part).unwrap(), sent);
    assert!(!f.paths.models_dir.join("tiny-model.bin").exists());
}

#[test]
fn mismatched_content_range_restarts_instead_of_appending() {
    let f = fixture();
    std::fs::create_dir_all(&f.paths.models_dir).unwrap();
    std::fs::write(
        f.paths.models_dir.join("tiny-model.bin.part"),
        &f.a[..100_000],
    )
    .unwrap();
    let (a, b) = (f.a.clone(), f.b.clone());
    let srv = Srv::start(Box::new(move |req| {
        let d = if req.url().ends_with("tiny-model.bin") {
            &a
        } else {
            &b
        };
        let ranged = req.headers().iter().any(|h| h.field.equiv("Range"));
        if ranged {
            // Lies: right length, but the bytes start at offset 7.
            let rest = d[7..7 + (d.len() - 100_000)].to_vec();
            let hdr = Header::from_bytes("Content-Range", "bytes 7-299999/300000").unwrap();
            let len = rest.len();
            let _ = req.respond(Response::new(
                StatusCode(206),
                vec![hdr],
                Cursor::new(rest),
                Some(len),
                None,
            ));
        } else {
            let _ = req.respond(Response::from_data(d.clone()));
        }
    }));
    let m = run(&f, &srv.base()).unwrap();
    assert_eq!(std::fs::read(&m.model).unwrap(), f.a);
    assert_eq!(std::fs::read(&m.voices).unwrap(), f.b);
    let seen = srv.seen();
    assert_eq!(seen[0].range.as_deref(), Some("bytes=100000-"));
    assert!(seen[1].range.is_none(), "restart must not send Range");
}

#[test]
fn early_eof_keeps_part_and_says_rerun_to_resume() {
    let f = fixture();
    let short = f.a[..60_000].to_vec();
    // No Content-Length (chunked), body ends cleanly early.
    let srv = Srv::start(Box::new(move |req| {
        let _ = req.respond(Response::new(
            StatusCode(200),
            vec![],
            Cursor::new(short.clone()),
            None,
            None,
        ));
    }));
    let e = run(&f, &srv.base()).unwrap_err();
    assert_what_why_fix(&e);
    assert!(!e.what.contains("verification"), "{e:?}");
    assert!(e.why.contains("ended early"), "{e:?}");
    assert!(e.fix.contains("claudible kokoro install") && e.fix.contains("resume"));
    let part = f.paths.models_dir.join("tiny-model.bin.part");
    assert_eq!(std::fs::read(&part).unwrap(), &f.a[..60_000]);
}

#[test]
fn switch_hint_only_while_engine_is_say() {
    use claudible::config::EngineKind;
    assert_eq!(
        claudible::models::switch_hint(EngineKind::Say),
        Some("To use it, run: claudible config set engine kokoro")
    );
    assert_eq!(claudible::models::switch_hint(EngineKind::Kokoro), None);
}

#[test]
fn damaged_file_is_replaced_only_when_checked() {
    let d = tempfile::tempdir().unwrap();
    let paths = Paths::under(d.path());
    std::fs::create_dir_all(&paths.models_dir).unwrap();
    let good: &'static str = Box::leak(sha(b"good").into_boxed_str());
    let file = |name| PinnedFile {
        name,
        sha256: good,
        bytes: 4,
        url_path: name,
    };
    std::fs::write(paths.models_dir.join("a"), b"good").unwrap();
    std::fs::write(paths.models_dir.join("b"), b"evil").unwrap();
    claudible::models::remove_damaged(&paths, &[file("a"), file("b"), file("c")]).unwrap();
    assert!(paths.models_dir.join("a").exists());
    assert!(!paths.models_dir.join("b").exists());
}

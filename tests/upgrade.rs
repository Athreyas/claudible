//! Asking for the newest version, against a local server only.
use sezit::upgrade::{newer_version, versions_at};
use tiny_http::{Response, Server};

fn answer(code: u16, body: &'static str) -> sezit::Result<(Option<String>, Option<String>)> {
    let server = Server::http("127.0.0.1:0").unwrap();
    let url = format!("http://{}/crate", server.server_addr());
    let t = std::thread::spawn(move || {
        let req = server.recv().unwrap();
        let _ = req.respond(Response::from_string(body).with_status_code(code));
    });
    let r = versions_at(&url);
    t.join().unwrap();
    r
}

#[test]
fn a_name_not_published_yet_has_nothing_newer() {
    assert_eq!(answer(404, "{}").unwrap(), (None, None));
    assert!(answer(500, "{}").is_err());
    assert!(answer(200, "not json").is_err());
    let body = r#"{"crate":{"max_version":"0.2.0-rc.1","max_stable_version":"0.1.0"}}"#;
    assert_eq!(
        answer(200, body).unwrap(),
        (Some("0.2.0-rc.1".into()), Some("0.1.0".into()))
    );
}

#[test]
fn an_older_release_is_never_offered() {
    // As when 0.1.0 is published while a build of the coming 0.2.0 is in use.
    let body = r#"{"crate":{"max_version":"0.1.0","max_stable_version":"0.1.0"}}"#;
    let (max, stable) = answer(200, body).unwrap();
    let newer = |v| newer_version(&v, max.as_deref(), stable.as_deref());
    for ahead in ["0.1.0", "0.2.0-rc.1", "0.2.0"] {
        assert_eq!(newer(ahead.parse().unwrap()), None, "{ahead}");
    }
    assert!(newer("0.1.0-rc.4".parse().unwrap()).is_some());
}

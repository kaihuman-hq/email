//! Tests against a local fake MCP server (std only). Security cases first.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::os::unix::fs::PermissionsExt;
use std::process::{Command, Output};
use std::sync::{Arc, Mutex};

const TOKEN: &str = "kmp_SECRETTOKENVALUE0123456789";

type Seen = Arc<Mutex<Vec<String>>>;

/// Serve `handler(request_text) -> raw response bytes` for each connection.
fn fake(handler: impl Fn(&str) -> Vec<u8> + Send + 'static) -> (String, Seen) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", l.local_addr().unwrap());
    let seen: Seen = Arc::default();
    let s2 = seen.clone();
    std::thread::spawn(move || {
        for conn in l.incoming() {
            let Ok(mut c) = conn else { continue };
            let mut buf = vec![0u8; 65536];
            let mut got = Vec::new();
            loop {
                let n = c.read(&mut buf).unwrap_or(0);
                got.extend_from_slice(&buf[..n]);
                let t = String::from_utf8_lossy(&got).to_string();
                if n == 0 || body_complete(&t) {
                    break;
                }
            }
            let req = String::from_utf8_lossy(&got).to_string();
            s2.lock().unwrap().push(req.clone());
            let _ = c.write_all(&handler(&req));
            let _ = c.flush();
        }
    });
    (url, seen)
}

fn body_complete(t: &str) -> bool {
    let Some((head, body)) = t.split_once("\r\n\r\n") else {
        return false;
    };
    let len = head
        .lines()
        .find_map(|l| {
            l.to_ascii_lowercase()
                .strip_prefix("content-length:")
                .map(|v| v.trim().parse::<usize>().unwrap_or(0))
        })
        .unwrap_or(0);
    body.len() >= len
}

fn http(status: &str, extra: &str, body: &str) -> Vec<u8> {
    format!("HTTP/1.1 {status}\r\n{extra}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len())
        .into_bytes()
}

fn ok(structured: &str) -> Vec<u8> {
    http(
        "200 OK",
        "",
        &format!(r#"{{"jsonrpc":"2.0","id":1,"result":{{"structuredContent":{structured}}}}}"#),
    )
}

fn token_file(mode: u32) -> (tempdir::Dir, String) {
    let d = tempdir::Dir::new();
    let p = d.path("token");
    std::fs::write(&p, format!("{TOKEN}\n")).unwrap();
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(mode)).unwrap();
    (d, p)
}

mod tempdir {
    pub struct Dir(std::path::PathBuf);
    impl Dir {
        pub fn new() -> Dir {
            let n = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let p = std::env::temp_dir().join(format!("email-cli-{}-{n}", std::process::id()));
            std::fs::create_dir_all(&p).unwrap();
            Dir(p)
        }
        pub fn path(&self, n: &str) -> String {
            self.0.join(n).to_string_lossy().into_owned()
        }
    }
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}

fn run(url: &str, file: &str, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_email-agent"))
        .args(args)
        .env_clear()
        .env("EMAIL_AGENT_URL", url)
        .env("EMAIL_AGENT_TOKEN_FILE", file)
        .output()
        .unwrap()
}

fn all(o: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    )
}

#[test]
fn token_file_with_loose_mode_is_refused() {
    for mode in [0o644, 0o640, 0o604, 0o660] {
        let (_d, f) = token_file(mode);
        let (url, seen) = fake(|_| ok("{}"));
        let o = run(&url, &f, &["whoami"]);
        assert_eq!(o.status.code(), Some(2), "mode {mode:o}");
        assert!(
            seen.lock().unwrap().is_empty(),
            "no request before the check"
        );
        assert!(!all(&o).contains(TOKEN));
    }
}

#[test]
fn missing_env_is_a_usage_error() {
    let o = Command::new(env!("CARGO_BIN_EXE_email-agent"))
        .arg("whoami")
        .env_clear()
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(2));
}

#[test]
fn http_to_a_non_loopback_host_is_refused() {
    let (_d, f) = token_file(0o600);
    for u in [
        "http://example.com",
        "http://10.0.0.5:8080",
        "ftp://localhost",
        "http://user:pw@127.0.0.1",
        "https://u:p@example.com",
    ] {
        let o = run(u, &f, &["whoami"]);
        assert_eq!(o.status.code(), Some(2), "{u}");
        assert!(!all(&o).contains(TOKEN));
    }
}

#[test]
fn redirects_are_not_followed_and_the_token_goes_nowhere_else() {
    let (_d, f) = token_file(0o600);
    let (other, other_seen) = fake(|_| ok("{}"));
    let loc = format!("{other}/mcp");
    let (url, seen) = fake(move |_| http("302 Found", &format!("Location: {loc}\r\n"), ""));
    let o = run(&url, &f, &["whoami"]);
    assert_eq!(o.status.code(), Some(1));
    assert_eq!(seen.lock().unwrap().len(), 1);
    assert!(
        other_seen.lock().unwrap().is_empty(),
        "token must not reach the other host"
    );
    assert!(!all(&o).contains(TOKEN));
}

#[test]
fn token_is_sent_as_bearer_but_never_printed() {
    let (_d, f) = token_file(0o600);
    let (url, seen) = fake(|_| ok(r#"{"scopes":["mail.search"]}"#));
    for args in [
        &["whoami"][..],
        &["--json", "whoami"],
        &["--help"],
        &["bogus"],
        &["call", "x", "notjson"],
    ] {
        let o = run(&url, &f, args);
        assert!(!all(&o).contains(TOKEN), "{args:?}");
    }
    let reqs = seen.lock().unwrap();
    assert!(
        reqs[0].contains(&format!("Bearer {TOKEN}"))
            || reqs[0]
                .to_lowercase()
                .contains(&format!("bearer {}", TOKEN.to_lowercase()))
    );
    assert!(reqs[0].starts_with("POST /mcp "));
    assert!(
        !reqs[0]
            .split("\r\n\r\n")
            .nth(1)
            .unwrap_or("")
            .contains(TOKEN)
    );
}

#[test]
fn http_errors_map_to_exit_codes_and_fixed_texts() {
    let (_d, f) = token_file(0o600);
    for (st, code, word) in [
        ("401 Unauthorized", 3, "not signed in"),
        ("403 Forbidden", 4, "not allowed"),
        ("429 Too Many Requests", 5, "too many"),
        ("503 Service Unavailable", 6, "paused"),
    ] {
        let (url, _) = fake(move |_| http(st, "", r#"{"echo":"server text kmp_leak"}"#));
        let o = run(&url, &f, &["whoami"]);
        assert_eq!(o.status.code(), Some(code), "{st}");
        let t = all(&o);
        assert!(t.contains(word), "{t}");
        assert!(
            !t.contains("server text"),
            "server text must not be printed"
        );
        assert!(!t.contains(TOKEN));
    }
    let (url, _) = fake(|_| http("500 Internal Server Error", "", "{}"));
    assert_eq!(run(&url, &f, &["whoami"]).status.code(), Some(1));
}

#[test]
fn terminal_escapes_in_mail_text_are_escaped() {
    let (_d, f) = token_file(0o600);
    let (url, _) = fake(|_| {
        ok(
            r#"{"items":[{"subject":"\u001b]0;pwn\u0007 \u001b[31mred\u009b2J \u202eevil \u200b x\u0000y"}]}"#,
        )
    });
    for args in [&["search", "x"][..], &["--json", "search", "x"]] {
        let o = run(&url, &f, args);
        assert_eq!(o.status.code(), Some(0));
        let s = String::from_utf8_lossy(&o.stdout).to_string();
        for bad in ['\u{1b}', '\u{7}', '\u{9b}', '\u{202e}', '\u{200b}', '\u{0}'] {
            assert!(!s.contains(bad), "{bad:?} in {s}");
        }
        assert!(s.contains("red") && s.contains("evil"));
    }
}

#[test]
fn answers_over_10_mb_are_refused() {
    let (_d, f) = token_file(0o600);
    // announced length
    let (url, _) = fake(|_| {
        format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            11 * 1024 * 1024
        )
        .into_bytes()
    });
    assert_eq!(run(&url, &f, &["whoami"]).status.code(), Some(1));
    // real bytes, chunked, no length
    let (url, _) = fake(|_| {
        let mut r = b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n".to_vec();
        r.extend(std::iter::repeat_n(b' ', 10 * 1024 * 1024 + 10));
        r
    });
    let o = run(&url, &f, &["whoami"]);
    assert_eq!(o.status.code(), Some(1));
    assert!(all(&o).contains("10 MB"));
}

#[test]
fn json_rpc_error_and_tool_error_exit_1() {
    let (_d, f) = token_file(0o600);
    let (url, _) = fake(|_| {
        http(
            "200 OK",
            "",
            r#"{"jsonrpc":"2.0","id":1,"error":{"code":-32601,"message":"nope"}}"#,
        )
    });
    assert_eq!(run(&url, &f, &["whoami"]).status.code(), Some(1));
    let (url, _) = fake(|_| {
        http(
            "200 OK",
            "",
            r#"{"jsonrpc":"2.0","id":1,"result":{"isError":true,"content":[{"type":"text","text":"bad"}]}}"#,
        )
    });
    assert_eq!(run(&url, &f, &["whoami"]).status.code(), Some(1));
}

fn body_of(req: &str) -> serde_json::Value {
    serde_json::from_str(req.split("\r\n\r\n").nth(1).unwrap()).unwrap()
}

#[test]
fn commands_map_to_tools() {
    let (_d, f) = token_file(0o600);
    let (url, seen) = fake(|_| ok(r#"{"ok":true}"#));
    let cases: &[(&[&str], &str, serde_json::Value)] = &[
        (&["whoami"], "whoami", serde_json::json!({})),
        (
            &["search", "from:a"],
            "search_mail",
            serde_json::json!({"query": "from:a"}),
        ),
        (
            &["list", "feed"],
            "list_mail",
            serde_json::json!({"view": "feed"}),
        ),
        (
            &["thread", "42"],
            "get_thread",
            serde_json::json!({"thread": "42"}),
        ),
        (
            &["contacts", "bo"],
            "find_contacts",
            serde_json::json!({"query": "bo"}),
        ),
        (
            &["events", "2026-12-01", "2026-12-08"],
            "list_events",
            serde_json::json!({"from": "2026-12-01", "to": "2026-12-08"}),
        ),
        (&["draft", "list"], "list_drafts", serde_json::json!({})),
        (
            &["draft", "get", "d1"],
            "get_draft",
            serde_json::json!({"draft": "d1"}),
        ),
        (&["call", "whoami", "{}"], "whoami", serde_json::json!({})),
    ];
    for (args, tool, a) in cases {
        assert_eq!(run(&url, &f, args).status.code(), Some(0), "{args:?}");
        let b = body_of(seen.lock().unwrap().last().unwrap());
        assert_eq!(b["method"], "tools/call");
        assert_eq!(b["params"]["name"], *tool);
        assert_eq!(b["params"]["arguments"], *a, "{args:?}");
    }
    // writes carry an idempotency key
    assert_eq!(run(&url, &f, &["draft", "rm", "d1"]).status.code(), Some(0));
    let b = body_of(seen.lock().unwrap().last().unwrap());
    assert_eq!(b["params"]["name"], "delete_draft");
    assert!(
        b["params"]["arguments"]["idem"]
            .as_str()
            .unwrap()
            .starts_with("cli-")
    );
    assert_eq!(
        run(
            &url,
            &f,
            &[
                "draft",
                "save",
                r#"{"to":["a@b.c"],"subject":"s","body":"hi"}"#
            ]
        )
        .status
        .code(),
        Some(0)
    );
    let b = body_of(seen.lock().unwrap().last().unwrap());
    assert_eq!(b["params"]["name"], "save_draft");
    assert!(b["params"]["arguments"]["idem"].is_string());
    assert_eq!(b["params"]["arguments"]["to"][0], "a@b.c");
    assert_eq!(
        run(&url, &f, &["draft", "send", "d1"]).status.code(),
        Some(0)
    );
    let b = body_of(seen.lock().unwrap().last().unwrap());
    assert_eq!(b["params"]["name"], "request_send");
    assert_eq!(b["params"]["arguments"]["draft"], "d1");
    assert!(b["params"]["arguments"]["idem"].is_string());
    // events needs both dates (the server requires them)
    assert_eq!(
        run(&url, &f, &["events", "2026-12-01"]).status.code(),
        Some(2)
    );
    // tools
    assert_eq!(run(&url, &f, &["tools"]).status.code(), Some(0));
    assert_eq!(
        body_of(seen.lock().unwrap().last().unwrap())["method"],
        "tools/list"
    );
}

#[test]
fn usage_errors_exit_2_and_help_exits_0() {
    let (_d, f) = token_file(0o600);
    let (url, seen) = fake(|_| ok("{}"));
    assert_eq!(run(&url, &f, &["nonsense"]).status.code(), Some(2));
    assert_eq!(run(&url, &f, &["call", "x", "[1]"]).status.code(), Some(2));
    assert_eq!(run(&url, &f, &["--help"]).status.code(), Some(0));
    assert!(seen.lock().unwrap().is_empty());
}

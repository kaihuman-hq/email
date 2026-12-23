//! `email-agent`: command line client for the Agent API (MCP over HTTP).

use serde_json::{Value, json};
use std::os::unix::fs::PermissionsExt;
use std::time::{SystemTime, UNIX_EPOCH};

pub const MAX_BODY: usize = 10 * 1024 * 1024;
pub const EXIT_FAIL: u8 = 1;
pub const EXIT_USAGE: u8 = 2;

const USAGE: &str = "email-agent: command line client for the mail Agent API

usage: email-agent [--json] <command> [args]

commands:
  whoami                          scopes and expiry of the token
  search <query> [cursor]         search mail
  list <view>                     needs-answer, waiting, feed, records, todo, needs-you, screener
  thread <id>                     newest messages of a thread
  contacts <query>                find contacts
  events <from> <to>              calendar events (dates, e.g. 2026-12-01)
  draft save <json>               save a draft (to, cc, subject, body, thread, draft)
  draft list | get <id> | rm <id>
  draft send <id>                 ask the owner to approve sending (never sends by itself)
  tools                           raw tool list
  call <tool> <json>              raw tool call

environment:
  EMAIL_AGENT_URL         server, https (http only on loopback)
  EMAIL_AGENT_TOKEN_FILE  file with the token, mode 0600

exit codes: 0 ok, 1 error, 2 usage or config, 3 not signed in (401),
4 not allowed (403), 5 too many calls (429), 6 paused or off (503)";

pub fn status_exit(status: u16) -> Option<(u8, &'static str)> {
    match status {
        401 => Some((3, "not signed in: the token is missing, expired or revoked")),
        403 => Some((4, "not allowed: the token lacks the scope for this call")),
        429 => Some((5, "too many calls: wait and try again")),
        503 => Some((6, "agent access is paused or off")),
        _ => None,
    }
}

/// Replace characters that can drive a terminal (controls, C1, bidi, tags, zero width).
pub fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        let u = c as u32;
        let bad = (u < 0x20 && c != '\n' && c != '\t')
            || (0x7f..=0x9f).contains(&u)
            || (0x200b..=0x200f).contains(&u)
            || (0x202a..=0x202e).contains(&u)
            || (0x2066..=0x2069).contains(&u)
            || u == 0x061c
            || u == 0xfeff
            || (0xe0000..=0xe007f).contains(&u);
        if bad {
            out.push_str(&format!("\\u{{{u:x}}}"));
        } else {
            out.push(c);
        }
    }
    out
}

fn sanitize(v: &mut Value) {
    match v {
        Value::String(s) => *s = escape(s),
        Value::Array(a) => a.iter_mut().for_each(sanitize),
        Value::Object(m) => {
            let old = std::mem::take(m);
            for (k, mut x) in old {
                sanitize(&mut x);
                m.insert(escape(&k), x);
            }
        }
        _ => {}
    }
}

fn is_loopback(host: &str) -> bool {
    let h = host.trim_start_matches('[').trim_end_matches(']');
    h == "localhost"
        || h.parse::<std::net::IpAddr>()
            .is_ok_and(|ip| ip.is_loopback())
}

pub fn endpoint(raw: &str) -> Result<reqwest::Url, String> {
    let mut url =
        reqwest::Url::parse(raw.trim()).map_err(|_| "EMAIL_AGENT_URL is not a URL".to_string())?;
    let host = url
        .host_str()
        .ok_or("EMAIL_AGENT_URL has no host")?
        .to_string();
    match url.scheme() {
        "https" => {}
        "http" if is_loopback(&host) => {}
        _ => return Err("EMAIL_AGENT_URL must be https (http only on loopback)".into()),
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err("EMAIL_AGENT_URL must not hold a user name or password".into());
    }
    url.set_query(None);
    url.set_fragment(None);
    if url.path().is_empty() || url.path() == "/" {
        url.set_path("/mcp");
    }
    Ok(url)
}

pub fn read_token(path: &str) -> Result<String, String> {
    let meta = std::fs::metadata(path).map_err(|_| "cannot read the token file".to_string())?;
    if !meta.is_file() {
        return Err("the token file is not a regular file".into());
    }
    if meta.permissions().mode() & 0o077 != 0 {
        return Err("the token file must have mode 0600 (chmod 600 <file>)".into());
    }
    let raw =
        std::fs::read_to_string(path).map_err(|_| "cannot read the token file".to_string())?;
    let t = raw.trim();
    if t.is_empty()
        || t.chars()
            .any(|c| c.is_control() || c.is_whitespace() || !c.is_ascii())
    {
        return Err("the token file does not hold a token".into());
    }
    Ok(t.to_string())
}

fn idem() -> String {
    let n = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    format!("cli-{n:x}-{:x}", std::process::id())
}

/// Parse the arguments into (tool, arguments). `None` tool with raw method for `tools`.
enum Call {
    Tool(String, Value),
    List,
}

fn parse(args: &[String]) -> Result<Call, String> {
    let a: Vec<&str> = args.iter().map(String::as_str).collect();
    let json_arg = |s: &str| -> Result<Value, String> {
        match serde_json::from_str::<Value>(s) {
            Ok(v) if v.is_object() => Ok(v),
            _ => Err("the argument must be a JSON object".into()),
        }
    };
    let tool = |n: &str, v: Value| Ok(Call::Tool(n.into(), v));
    match a.as_slice() {
        ["whoami"] => tool("whoami", json!({})),
        ["search", q] => tool("search_mail", json!({"query": q})),
        ["search", q, c] => tool("search_mail", json!({"query": q, "cursor": c})),
        ["list", v] => tool("list_mail", json!({"view": v})),
        ["thread", id] => tool("get_thread", json!({"thread": id})),
        ["contacts", q] => tool("find_contacts", json!({"query": q})),
        ["events", f, t] => tool("list_events", json!({"from": f, "to": t})),
        ["draft", "save", j] => {
            let mut v = json_arg(j)?;
            v["idem"] = json!(idem());
            tool("save_draft", v)
        }
        ["draft", "send", id] => tool("request_send", json!({"draft": id, "idem": idem()})),
        ["draft", "list"] => tool("list_drafts", json!({})),
        ["draft", "get", id] => tool("get_draft", json!({"draft": id})),
        ["draft", "rm", id] => tool("delete_draft", json!({"draft": id, "idem": idem()})),
        ["tools"] => Ok(Call::List),
        ["call", name, j] => tool(name, json_arg(j)?),
        _ => Err("unknown command or wrong arguments (see --help)".into()),
    }
}

fn out(s: &str) {
    println!("{s}");
}

fn err(s: &str) {
    eprintln!("email-agent: {}", escape(s));
}

pub async fn run(args: &[String], env: &dyn Fn(&str) -> Option<String>) -> u8 {
    let mut json_out = false;
    let rest: Vec<String> = args
        .iter()
        .filter(|x| {
            if *x == "--json" {
                json_out = true;
                false
            } else {
                true
            }
        })
        .cloned()
        .collect();
    if rest.is_empty()
        || rest
            .iter()
            .any(|x| x == "--help" || x == "-h" || x == "help")
    {
        out(USAGE);
        return if rest.is_empty() { EXIT_USAGE } else { 0 };
    }
    let call = match parse(&rest) {
        Ok(c) => c,
        Err(e) => {
            err(&e);
            return EXIT_USAGE;
        }
    };
    let Some(url) = env("EMAIL_AGENT_URL") else {
        err("EMAIL_AGENT_URL is not set");
        return EXIT_USAGE;
    };
    let url = match endpoint(&url) {
        Ok(u) => u,
        Err(e) => {
            err(&e);
            return EXIT_USAGE;
        }
    };
    let Some(file) = env("EMAIL_AGENT_TOKEN_FILE") else {
        err("EMAIL_AGENT_TOKEN_FILE is not set");
        return EXIT_USAGE;
    };
    let token = match read_token(&file) {
        Ok(t) => t,
        Err(e) => {
            err(&e);
            return EXIT_USAGE;
        }
    };
    let body = match &call {
        Call::List => json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}),
        Call::Tool(n, a) => json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": {"name": n, "arguments": a}}),
    };
    let mut result = match send(url, &token, &body).await {
        Ok(v) => v,
        Err(code) => return code,
    };
    if let Some(e) = result.get("error") {
        let m = e
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("server error");
        err(m);
        return EXIT_FAIL;
    }
    let mut res = result
        .get_mut("result")
        .map(Value::take)
        .unwrap_or(Value::Null);
    let failed = res.get("isError").and_then(Value::as_bool).unwrap_or(false);
    if let Some(sc) = res.get_mut("structuredContent") {
        res = sc.take();
    } else if let Some(t) = res.pointer("/content/0/text").and_then(Value::as_str) {
        res = serde_json::from_str(t).unwrap_or_else(|_| json!(t));
    }
    sanitize(&mut res);
    let text = if json_out {
        res.to_string()
    } else {
        serde_json::to_string_pretty(&res).unwrap_or_default()
    };
    if failed {
        err(&text);
        return EXIT_FAIL;
    }
    out(&text);
    0
}

async fn send(url: reqwest::Url, token: &str, body: &Value) -> Result<Value, u8> {
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(std::time::Duration::from_secs(30))
        .build()
        .map_err(|_| {
            err("cannot start the HTTP client");
            EXIT_FAIL
        })?;
    let mut auth =
        reqwest::header::HeaderValue::from_str(&format!("Bearer {token}")).map_err(|_| {
            err("the token file does not hold a token");
            EXIT_USAGE
        })?;
    auth.set_sensitive(true);
    let mut resp = client
        .post(url)
        .header(reqwest::header::AUTHORIZATION, auth)
        .header("accept", "application/json")
        .header("mcp-protocol-version", "2025-06-18")
        .json(body)
        .send()
        .await
        .map_err(|e| {
            err(if e.is_timeout() {
                "the server did not answer in time"
            } else {
                "cannot reach the server"
            });
            EXIT_FAIL
        })?;
    let status = resp.status().as_u16();
    if let Some((code, text)) = status_exit(status) {
        err(text);
        return Err(code);
    }
    if (300..400).contains(&status) {
        err("the server answered with a redirect; not followed");
        return Err(EXIT_FAIL);
    }
    if !(200..300).contains(&status) {
        err(&format!("the server answered HTTP {status}"));
        return Err(EXIT_FAIL);
    }
    if resp.content_length().is_some_and(|n| n > MAX_BODY as u64) {
        err("the answer is larger than 10 MB; refused");
        return Err(EXIT_FAIL);
    }
    let mut buf: Vec<u8> = Vec::new();
    loop {
        match resp.chunk().await {
            Ok(Some(c)) => {
                if buf.len() + c.len() > MAX_BODY {
                    err("the answer is larger than 10 MB; refused");
                    return Err(EXIT_FAIL);
                }
                buf.extend_from_slice(&c);
            }
            Ok(None) => break,
            Err(_) => {
                err("the connection broke while reading the answer");
                return Err(EXIT_FAIL);
            }
        }
    }
    serde_json::from_slice(&buf).map_err(|_| {
        err("the answer is not JSON");
        EXIT_FAIL
    })
}

#[cfg(test)]
mod tests {
    use super::escape;

    #[test]
    fn escape_drops_every_bidi_control() {
        for c in [
            '\u{061c}', '\u{200e}', '\u{202e}', '\u{2067}', '\u{1b}', '\u{9b}',
        ] {
            let out = escape(&format!("a{c}b"));
            assert!(!out.contains(c), "{:x} kept", c as u32);
        }
        assert_eq!(escape("plain\ntext"), "plain\ntext");
    }
}

//! Result shaping for agent answers (plan D9): mail text in, inert plain text out.
//!
//! Pipeline of [`clean`]: HTML to text without hidden elements (ammonia tree, then a walk over
//! its normalized output), entity decode, full-width ASCII folded, invisible / control / bidi /
//! tag characters removed, blank runs collapsed, URLs to `[link: host]`, markdown and tag syntax
//! broken up, `[[` / `]]` split (no marker look-alike), cap with [`TRUNCATED`].
//! Residual: colour tricks (white on white) are not detected; no Unicode normalization.

use ring::rand::{SecureRandom, SystemRandom};
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

/// Per message body.
pub const MSG_CAP: usize = 20_000;
/// Per tool result.
pub const RESULT_CAP: usize = 60_000;
/// Per list excerpt.
pub const EXCERPT_CAP: usize = 200;
/// Appended when text was cut.
pub const TRUNCATED: &str = "\n[truncated]";

/// Wraps mail-derived text in a block whose markers carry a random 128-bit nonce.
pub struct Shaper {
    nonce: String,
}

impl Shaper {
    pub fn new(nonce: [u8; 16]) -> Shaper {
        let nonce = nonce.iter().map(|b| format!("{b:02x}")).collect();
        Shaper { nonce }
    }

    /// Fresh nonce from the OS generator; one per response.
    pub fn random() -> Shaper {
        let mut n = [0u8; 16];
        // SystemRandom only fails when the OS has no randomness at all: refuse to answer then.
        SystemRandom::new()
            .fill(&mut n)
            .expect("OS random generator");
        Shaper::new(n)
    }

    pub fn nonce(&self) -> &str {
        &self.nonce
    }

    pub fn open(&self) -> String {
        format!("[[mail:{}]]", self.nonce)
    }

    pub fn close(&self) -> String {
        format!("[[/mail:{}]]", self.nonce)
    }

    /// Marked block. The content cannot hold `[[` (split) nor this nonce (replaced), so it cannot
    /// close the block. Pass text through [`clean`] / [`line`] first; this only escapes.
    pub fn mail(&self, text: &str) -> String {
        let text: String = text.chars().filter(|c| !removed(*c)).collect();
        let text = replace_ci(&text, &self.nonce, "[nonce]");
        let inner = split_brackets(&text);
        format!("{}{inner}{}", self.open(), self.close())
    }
}

/// Clean mail text (`is_html`: sanitized or raw HTML) and cap it at `cap` chars.
pub fn clean(input: &str, is_html: bool, cap: usize) -> String {
    let (text, partial) = if is_html {
        html_to_text(input, cap)
    } else {
        (input.to_string(), false)
    };
    let text = collapse(&strip_chars(&text), false);
    let out = cut(&neutralize(&text), cap);
    if partial && !out.ends_with(TRUNCATED) {
        return out + TRUNCATED;
    }
    out
}

/// Single-line field (subject, sender name, file name): like [`clean`], line breaks become spaces.
pub fn line(input: &str, cap: usize) -> String {
    let text = collapse(&strip_chars(input), true);
    cut(&neutralize(&text), cap)
}

/// Cap shared by all mail fields of one result.
pub struct Budget {
    left: usize,
}

impl Budget {
    pub fn new(cap: usize) -> Budget {
        Budget { left: cap }
    }

    pub fn left(&self) -> usize {
        self.left
    }

    /// `text` when it fits, else its head up to the budget plus [`TRUNCATED`].
    pub fn take(&mut self, text: &str) -> String {
        let n = text.chars().count();
        if n <= self.left {
            self.left -= n;
            return text.to_string();
        }
        let out = cut(text, self.left);
        self.left = 0;
        out
    }
}

fn cut(text: &str, cap: usize) -> String {
    match text.char_indices().nth(cap) {
        None => text.to_string(),
        Some((i, _)) => format!("{}{TRUNCATED}", &text[..i]),
    }
}

// ---------- characters ----------

/// Invisible, control, bidi, tag and variation characters: removed, never shown.
fn removed(c: char) -> bool {
    let u = c as u32;
    matches!(u,
        0x00..=0x08 | 0x0B | 0x0C | 0x0E..=0x1F | 0x7F..=0x9F
        | 0xAD | 0x34F | 0x61C | 0x115F | 0x1160 | 0x17B4 | 0x17B5 | 0x180B..=0x180F
        | 0x200B..=0x200F | 0x202A..=0x202E | 0x2060..=0x206F | 0x3164
        | 0xFE00..=0xFE0F | 0xFEFF | 0xFFA0 | 0xFFF9..=0xFFFB
        | 0x1D173..=0x1D17A | 0xE0000..=0xE0FFF)
}

/// Removes [`removed`] characters, folds full-width ASCII, maps line / space separators.
fn strip_chars(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\r' => {
                if chars.peek() != Some(&'\n') {
                    out.push('\n');
                }
            }
            '\n' | '\u{2028}' | '\u{2029}' | '\u{85}' => out.push('\n'),
            '\t' | '\u{A0}' | '\u{2000}'..='\u{200A}' | '\u{202F}' | '\u{205F}' | '\u{3000}' => {
                out.push(' ')
            }
            '\u{FF01}'..='\u{FF5E}' => {
                out.push(char::from_u32(c as u32 - 0xFF01 + 0x21).unwrap_or(' '))
            }
            c if removed(c) => {}
            c => out.push(c),
        }
    }
    out
}

/// Spaces collapse to one; at most one blank line; trimmed. `single`: newlines become spaces.
fn collapse(s: &str, single: bool) -> String {
    let mut out = String::with_capacity(s.len());
    let mut nl = 0;
    let mut space = false;
    for c in s.chars() {
        if c == '\n' && !single {
            nl += 1;
            space = false;
        } else if c == ' ' || c == '\n' {
            space = true;
        } else {
            if !out.is_empty() {
                if nl > 0 {
                    out.push_str(if nl > 1 { "\n\n" } else { "\n" });
                } else if space {
                    out.push(' ');
                }
            }
            nl = 0;
            space = false;
            out.push(c);
        }
    }
    out
}

// ---------- URLs, markup, markers ----------

static URL: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(concat!(
        // 1, 2: listed schemes (the first five also inside words); 3: rest.
        r"(?i)(?:(https?|data|javascript|vbscript|file)|\b(ftps?|sftp|blob|wss?|mailto|intent|jar|view-source)):(\S*)",
        // 4, 5: any other scheme with a path or query (`magnet:?`, `hxxps://`).
        r"|\b([a-z][a-z0-9+.-]{1,30}):([/?\\]\S*)",
        // 6: www host.
        r"|\b(www\.[\p{L}\p{N}_-]+(?:\.[\p{L}\p{N}_-]+)*)\S*",
        // 7: host (IDN too) or IPv4, then a path, query or fragment.
        r"|((?:[\p{L}\p{N}_-]+\.)+\p{L}[\p{L}\p{N}-]{1,62}|\d{1,3}(?:\.\d{1,3}){3})\.?(?::\d{1,5})?[/?#]\S*",
        // 8, 9: protocol-relative.
        r"|(^|[\s(\[<'])//([\p{L}\p{N}_-]+(?:\.[\p{L}\p{N}_-]+)+)\S*",
    ))
    .expect("url regex")
});

/// URLs to `[link: host]`, then markdown / tag syntax and marker brackets broken up.
fn neutralize(s: &str) -> String {
    let s = URL.replace_all(s, |c: &regex::Captures| {
        let all = c.get(0).map_or("", |m| m.as_str());
        // Trailing punctuation goes back to the prose; the scheme and its colon always stay in.
        let min = c
            .get(3)
            .or(c.get(5))
            .map_or(0, |r| r.start() - c.get(0).map_or(0, |m| m.start()));
        let kept = trim_tail(all, min);
        let tail = &all[kept.len()..];
        if let Some(scheme) = c.get(1).or(c.get(2)) {
            let rest = &kept[min..];
            if rest.is_empty() {
                // Prose like "data: 5 rows": keep the word, break the scheme.
                return format!("{} :{tail}", scheme.as_str());
            }
            let host = match scheme.as_str().to_ascii_lowercase().as_str() {
                "mailto" => mail_host(rest),
                "data" | "javascript" | "vbscript" | "blob" | "intent" | "jar" | "view-source" => {
                    None
                }
                _ => authority_host(rest),
            };
            return link(host) + tail;
        }
        if c.get(5).is_some() {
            let rest = &kept[min..];
            let host = if rest.starts_with("//") {
                authority_host(rest)
            } else {
                None
            };
            return link(host) + tail;
        }
        if let Some(h) = c.get(6).or(c.get(7)) {
            return link(valid_host(h.as_str())) + tail;
        }
        let pre = c.get(8).map_or("", |m| m.as_str());
        let host = c.get(9).map(|m| m.as_str()).and_then(valid_host);
        format!("{pre}{}{tail}", link(host))
    });
    let s = s.replace("![", "! [").replace("](", "] (");
    split_brackets(&break_tags(&s))
}

/// `s` without trailing punctuation (a `)` only when unbalanced), never shorter than `min`.
fn trim_tail(s: &str, min: usize) -> &str {
    let mut end = s.len();
    while end > min {
        let Some(c) = s[..end].chars().next_back() else {
            break;
        };
        let strip = match c {
            '.' | ',' | ';' | ':' | '!' | '?' | ']' | '}' | '\'' | '"' => true,
            ')' => s[..end].matches('(').count() < s[..end].matches(')').count(),
            _ => false,
        };
        if !strip {
            break;
        }
        end -= c.len_utf8();
    }
    &s[..end]
}

fn link(host: Option<String>) -> String {
    match host {
        Some(h) => format!("[link: {h}]"),
        None => "[link]".to_string(),
    }
}

fn authority_host(rest: &str) -> Option<String> {
    let rest = rest.trim_start_matches(['/', '\\']);
    let end = rest.find(['/', '?', '#', '\\']).unwrap_or(rest.len());
    let auth = &rest[..end];
    let host = auth.rsplit_once('@').map_or(auth, |(_, h)| h);
    let host = if host.starts_with('[') {
        host.split_inclusive(']').next().unwrap_or(host)
    } else {
        host.split(':').next().unwrap_or(host)
    };
    valid_host(host)
}

fn mail_host(rest: &str) -> Option<String> {
    let end = rest.find(['?', '&', '#']).unwrap_or(rest.len());
    rest[..end]
        .rsplit_once('@')
        .and_then(|(_, h)| valid_host(h))
}

fn valid_host(h: &str) -> Option<String> {
    let h = h.trim_end_matches('.').to_lowercase();
    let ipv6 = h.len() > 2
        && h.starts_with('[')
        && h.ends_with(']')
        && h[1..h.len() - 1]
            .chars()
            .all(|c| c.is_ascii_hexdigit() || c == ':' || c == '.');
    let name = !h.is_empty()
        && h.len() <= 253
        && h.contains('.')
        && h.chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '.' | '-' | '_'));
    (ipv6 || name).then_some(h)
}

/// `<x`, `</`, `<!`, `<?` get a space, so no text reads as a tag.
fn break_tags(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut lt = false;
    for c in s.chars() {
        if lt && (c.is_ascii_alphabetic() || matches!(c, '/' | '!' | '?')) {
            out.push(' ');
        }
        lt = c == '<';
        out.push(c);
    }
    out
}

/// `[[` and `]]` never stand next to each other: a space goes between.
fn split_brackets(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev = '\0';
    for c in s.chars() {
        if (c == '[' || c == ']') && prev == c {
            out.push(' ');
        }
        out.push(c);
        prev = c;
    }
    out
}

fn replace_ci(s: &str, needle: &str, with: &str) -> String {
    let lower = s.to_ascii_lowercase();
    let mut out = String::with_capacity(s.len());
    let mut last = 0;
    for (i, _) in lower.match_indices(needle) {
        if i >= last {
            out.push_str(&s[last..i]);
            out.push_str(with);
            last = i + needle.len();
        }
    }
    out.push_str(&s[last..]);
    out
}

// ---------- HTML ----------

/// Tags whose content never shows.
const DROP: [&str; 15] = [
    "script", "style", "title", "template", "noscript", "iframe", "object", "embed", "svg", "math",
    "select", "textarea", "head", "frameset", "noframes",
];

static TAG_NAME: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r"<([A-Za-z][A-Za-z0-9:_.-]{0,63})").expect("tag regex"));

/// Ammonia with every tag of this input allowed (an unknown tag would otherwise be unwrapped
/// and lose its hiding attributes), only the hiding attributes kept, [`DROP`] tags emptied.
fn text_cleaner(names: &HashSet<String>) -> ammonia::Builder<'_> {
    let mut tags: HashSet<&str> = ammonia::Builder::default().clone_tags();
    tags.extend(names.iter().map(String::as_str));
    tags.retain(|t| !DROP.contains(t));
    let mut b = ammonia::Builder::default();
    b.tags(tags)
        .tag_attributes(HashMap::new())
        .generic_attributes(HashSet::from([
            "style",
            "hidden",
            "aria-hidden",
            "class",
            "id",
            "open",
        ]))
        .link_rel(None)
        .clean_content_tags(HashSet::from(DROP));
    b
}

/// Raw HTML read at most (bytes): `cap` chars of text rarely need more; cutting HTML only
/// drops content, an open hidden element stays hidden.
fn html_in_max(cap: usize) -> usize {
    cap.saturating_mul(24).max(64 * 1024)
}

const BLOCK: [&str; 24] = [
    "p",
    "div",
    "br",
    "tr",
    "li",
    "ul",
    "ol",
    "table",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "blockquote",
    "pre",
    "hr",
    "section",
    "article",
    "header",
    "footer",
    "dt",
    "dd",
    "center",
];
const VOID: [&str; 6] = ["br", "hr", "img", "wbr", "col", "area"];

/// Text of the visible elements and whether input was left out. Walks ammonia's serialization:
/// well nested, attributes double-quoted, text `<` escaped, comments gone.
fn html_to_text(html: &str, cap: usize) -> (String, bool) {
    let mut partial = false;
    let mut html = html;
    let max = html_in_max(cap);
    if html.len() > max {
        let mut end = max;
        while !html.is_char_boundary(end) {
            end -= 1;
        }
        html = &html[..end];
        partial = true;
    }
    let names: HashSet<String> = TAG_NAME
        .captures_iter(html)
        .map(|c| c[1].to_ascii_lowercase())
        .collect();
    let sheet = Sheet::read(html);
    let clean = text_cleaner(&names).clean(html).to_string();
    let out_max = cap.saturating_mul(8).saturating_add(1024);
    let mut out = String::with_capacity(clean.len().min(out_max) / 2);
    let mut stack: Vec<(String, bool)> = Vec::new();
    let mut hidden = 0usize;
    let mut rest = clean.as_str();
    while let Some(start) = rest.find('<') {
        if hidden == 0 {
            push_text(&mut out, &rest[..start]);
            if out.len() > out_max {
                return (out, true);
            }
        }
        let t = &rest[start..];
        let end = t.find('>').map_or(t.len(), |i| i + 1);
        let tag = &t[1..end.saturating_sub(1).max(1)];
        rest = &t[end..];
        if let Some(name) = tag.strip_prefix('/') {
            let name = name.trim().to_ascii_lowercase();
            if let Some(pos) = stack.iter().rposition(|(n, _)| *n == name) {
                for (_, h) in stack.drain(pos..) {
                    hidden -= usize::from(h);
                }
            }
            block_break(&mut out, &name, hidden);
            continue;
        }
        let name_end = tag.find(|c: char| c.is_whitespace()).unwrap_or(tag.len());
        let name = tag[..name_end].to_ascii_lowercase();
        block_break(&mut out, &name, hidden);
        if VOID.contains(&name.as_str()) {
            continue;
        }
        let attrs = &tag[name_end..];
        // A closed <details> shows only its summary; the summary is dropped with it.
        let closed = name == "details" && !ATTR.captures_iter(attrs).any(|c| &c[1] == "open");
        let h = closed || sheet.tags.contains(&name) || is_hidden(attrs, &sheet);
        hidden += usize::from(h);
        stack.push((name, h));
    }
    if hidden == 0 {
        push_text(&mut out, rest);
    }
    (out, partial)
}

fn block_break(out: &mut String, name: &str, hidden: usize) {
    if hidden > 0 {
        return;
    }
    if BLOCK.contains(&name) {
        out.push('\n');
    } else if name == "td" || name == "th" {
        out.push(' ');
    }
}

fn push_text(out: &mut String, text: &str) {
    out.push_str(&decode(text));
}

fn decode(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
}

static ATTR: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(r#"([A-Za-z_:][-A-Za-z0-9_:.]*)(?:="([^"]*)")?"#).expect("attr regex")
});

/// Attributes of one serialized tag: `hidden`, `aria-hidden="true"`, a hiding style, or a class
/// / id that a top-level `<style>` rule hides.
fn is_hidden(attrs: &str, sheet: &Sheet) -> bool {
    ATTR.captures_iter(attrs).any(|c| {
        let value = decode(c.get(2).map_or("", |m| m.as_str())).to_ascii_lowercase();
        match c[1].to_ascii_lowercase().as_str() {
            "hidden" => true,
            "aria-hidden" => value.trim() == "true",
            "style" => hiding_style(&value),
            "class" => value.split_whitespace().any(|v| sheet.classes.contains(v)),
            "id" => sheet.ids.contains(value.trim()),
            _ => false,
        }
    })
}

static STYLE_BLOCK: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(r"(?is)<style[^>]*>(.*?)(?:</style\s*>|$)").expect("style regex")
});
static CSS_COMMENT: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r"(?s)/\*.*?(?:\*/|$)").expect("css comment regex"));
static SELECTOR: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r"([.#])(-?[_a-zA-Z][-_a-zA-Z0-9]*)").expect("sel regex"));

/// Tags, classes and ids hidden by top-level rules of the mail's `<style>` blocks. Rules inside
/// `@media` / `@supports` are skipped (responsive mail hides desktop parts on phones there).
#[derive(Default)]
struct Sheet {
    tags: HashSet<String>,
    classes: HashSet<String>,
    ids: HashSet<String>,
}

impl Sheet {
    fn read(html: &str) -> Sheet {
        let mut sheet = Sheet::default();
        for c in STYLE_BLOCK.captures_iter(html) {
            let css = CSS_COMMENT.replace_all(&c[1], " ").to_ascii_lowercase();
            for (selector, decls) in top_rules(&css) {
                if !hiding_style(decls) {
                    continue;
                }
                // The element a rule hides is its last compound: `.a .b` hides `.b`, not `.a`.
                for part in selector.split(',') {
                    let last = part.split_whitespace().next_back().unwrap_or("");
                    let last = last.rsplit(['>', '+', '~']).next().unwrap_or(last);
                    let tag: String = last
                        .chars()
                        .take_while(|c| c.is_ascii_alphanumeric() || *c == '-')
                        .collect();
                    if tag.starts_with(|c: char| c.is_ascii_alphabetic()) {
                        sheet.tags.insert(tag);
                    }
                    for m in SELECTOR.captures_iter(last) {
                        let set = if &m[1] == "." {
                            &mut sheet.classes
                        } else {
                            &mut sheet.ids
                        };
                        set.insert(m[2].to_string());
                    }
                }
            }
        }
        sheet
    }
}

/// `(selector, declarations)` of rules at brace depth 0; at-rule blocks skipped whole.
fn top_rules(css: &str) -> Vec<(&str, &str)> {
    let mut out = Vec::new();
    let mut depth = 0usize;
    let mut start = 0;
    let mut open = 0;
    let mut at_rule = false;
    for (i, c) in css.char_indices() {
        match c {
            '{' => {
                if depth == 0 {
                    open = i;
                    at_rule = css[start..i].trim_start().starts_with('@');
                }
                depth += 1;
            }
            '}' if depth > 0 => {
                depth -= 1;
                if depth == 0 {
                    if !at_rule {
                        out.push((&css[start..open], &css[open + 1..i]));
                    }
                    start = i + 1;
                }
            }
            ';' if depth == 0 => start = i + 1,
            _ => {}
        }
    }
    out
}

/// Lower-cased inline CSS that hides its element. A CSS escape counts as hiding (no decoding).
fn hiding_style(style: &str) -> bool {
    // Escapes, comments and computed values are not evaluated: treated as hiding.
    if [
        "\\", "/*", "calc(", "var(", "env(", "clamp(", "min(", "max(", "attr(",
    ]
    .iter()
    .any(|k| style.contains(k))
    {
        return true;
    }
    let mut decl: HashMap<String, String> = HashMap::new();
    for d in style.split(';') {
        if let Some((k, v)) = d.split_once(':') {
            let v = v.replace("!important", "");
            decl.insert(k.trim().to_string(), v.trim().to_string());
        }
    }
    let get = |k: &str| decl.get(k).map(String::as_str).unwrap_or("");
    let num = |v: &str| {
        v.trim_end_matches(|c: char| c.is_ascii_alphabetic() || c == '%')
            .trim()
            .parse::<f64>()
            .ok()
    };
    let zero = |v: &str| num(v).is_some_and(|x| x <= 0.0);
    // Sizes up to 1px (the "sr-only" / preheader box) count when the box clips.
    let tiny = |v: &str| num(v).is_some_and(|x| x <= 1.0 && (x <= 0.0 || v.ends_with("px")));
    let negative_far = |v: &str| num(v).is_some_and(|x| x <= -100.0);
    let opacity = get("opacity");
    let transparent_opacity = num(opacity).is_some_and(|x| {
        if opacity.ends_with('%') {
            x <= 1.0
        } else {
            x <= 0.01
        }
    });
    let clipped = ["overflow", "overflow-x", "overflow-y"]
        .iter()
        .any(|k| matches!(get(k), "hidden" | "clip"));
    let clip_path = get("clip-path");
    get("display") == "none"
        || matches!(get("visibility"), "hidden" | "collapse")
        || zero(get("font-size"))
        || transparent_opacity
        || transparent(get("color"))
        || SCALE0.is_match(get("transform"))
        || (!clip_path.is_empty() && clip_path != "none")
        || get("clip").starts_with("rect(")
        || negative_far(get("text-indent"))
        || (clipped
            && ["height", "max-height", "width", "max-width"]
                .iter()
                .any(|k| tiny(get(k))))
        || (matches!(get("position"), "absolute" | "fixed")
            && ["left", "top", "right", "bottom"]
                .iter()
                .any(|k| negative_far(get(k))))
}

static SCALE0: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(r"scale(?:[xyz]|3d)?\(\s*-?0*\.?0*\s*[,)]").expect("scale regex")
});

/// `transparent`, or a colour with alpha 0 (`rgba(..,0)`, `hsla(.. / 0)`, `#0000`, `#rrggbb00`).
fn transparent(color: &str) -> bool {
    let c: String = color.chars().filter(|c| !c.is_whitespace()).collect();
    if c == "transparent" {
        return true;
    }
    if let Some(hex) = c.strip_prefix('#') {
        return match hex.len() {
            4 => hex.ends_with('0'),
            8 => hex.ends_with("00"),
            _ => false,
        };
    }
    if c.contains('(') && c.ends_with(')') {
        let inner = &c[c.find('(').unwrap_or(0) + 1..c.len() - 1];
        let parts: Vec<&str> = inner.split([',', '/']).collect();
        if parts.len() == 4 {
            let a = parts[3];
            let v = a.trim_end_matches('%').parse::<f64>().unwrap_or(1.0);
            return v <= 0.0;
        }
    }
    false
}

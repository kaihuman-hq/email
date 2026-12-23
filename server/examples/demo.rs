//! UI demo: serve the app on an in-memory DB seeded with sample (fake) mail.
//! No IMAP, no sending. `DEMO_TOKEN=demo cargo run -p email-server --example demo`
//! then open http://127.0.0.1:8099 and sign in with the token.
//! Mock mode (design review, no login, "Mock data" badge):
//! `DEMO_MOCK=1 cargo run -p email-server --example demo` (or `-- --mock`).

use std::sync::Arc;

#[path = "demo/agent_draft.rs"]
mod agent_draft;
#[path = "demo/agents.rs"]
mod agents;
#[path = "demo/attachments.rs"]
mod attachments;
#[path = "demo/bulk.rs"]
mod bulk;
#[path = "demo/calendar.rs"]
mod calendar;
#[path = "demo/empty.rs"]
mod empty;
#[path = "demo/extra.rs"]
mod extra;
#[path = "demo/failed.rs"]
mod failed;
#[path = "demo/home.rs"]
mod home;
#[path = "demo/invites.rs"]
mod invites;
#[path = "demo/mobile.rs"]
mod mobile;
#[path = "demo/projects.rs"]
mod projects;
#[path = "demo/proposals.rs"]
mod proposals;
#[path = "demo/search.rs"]
mod search;
#[path = "demo/security.rs"]
mod security;
#[path = "demo/sync.rs"]
mod sync;
#[path = "demo/today.rs"]
mod today;
#[path = "demo/zero.rs"]
mod zero;
#[path = "demo/zero_sweep.rs"]
mod zero_sweep;

use email_server::config::Config;
use email_server::db::smart_rules::{self, RuleInput};
use email_server::db::threads::{NewMessage, set_suggest_feed, upsert_message};
use email_server::db::workflow::{self as wf, SpamRow};
use email_server::db::{Container, Db, now_unix};
use email_server::imap::ImapCommand;
use email_server::sender::SenderRegistry;
use email_server::web::{AppState, serve};
use email_server::workflow::Headers;
use email_server::workflow::smart::{Action, Condition, Conditions, Field, MatchMode, Op};
use tokio::sync::{broadcast, mpsc};

const CFG: &str = r#"
[server]
auth_token_env = "DEMO_TOKEN"
[gmail]
username = "me@example.com"
[providers.cf]
type = "cloudflare"
account_id = "a"
api_token_env = "DEMO_TOKEN"
[[identities]]
email = "me@example.com"
name = "Sam Example"
provider = "cf"
default = true
signature = """**Sam Example**
Design lead, [Example Co](https://example.com)"""
[[identities]]
email = "sam@work.example"
name = "Sam at Work"
provider = "cf"
signature = "Sam · Example Co\nsam@work.example"
[dev]
extra_senders = ["builds.example.org"]
[calendar]
enabled = true
"#;

struct Sample {
    thrid: i64,
    c: Container,
    from: (&'static str, &'static str),
    subject: &'static str,
    body: &'static str,
    ago_min: i64,
    read: bool,
    attach: bool,
}

#[allow(clippy::too_many_arguments)] // compact sample table
const fn s(
    thrid: i64,
    c: Container,
    from: (&'static str, &'static str),
    subject: &'static str,
    body: &'static str,
    ago_min: i64,
    read: bool,
    attach: bool,
) -> Sample {
    Sample {
        thrid,
        c,
        from,
        subject,
        body,
        ago_min,
        read,
        attach,
    }
}

fn samples() -> Vec<Sample> {
    use Container::*;
    vec![
        s(
            1,
            Screener,
            ("Nora Lindqvist", "nora@studio-north.example"),
            "Intro: design help for your launch?",
            "Hi Sam, a mutual friend mentioned you might need a hand with the launch visuals. Would a short call next week work?",
            25,
            false,
            false,
        ),
        s(
            2,
            Screener,
            ("The Weekly Byte", "news@weeklybyte.example"),
            "Issue #212: Rust in the browser, again",
            "This week: WASM component model lands, a new HTMX release and five tools we liked.",
            // Newest Screener entry: the first card carries a suggested destination (Feed, F5).
            10,
            false,
            false,
        ),
        s(
            3,
            Screener,
            ("", "billing@cloudhost.example"),
            "Your trial ends in 3 days",
            "Upgrade now to keep your projects running without interruption.",
            60 * 26,
            false,
            false,
        ),
        s(
            10,
            NeedsAnswer,
            ("Maya Chen", "maya@acme.example"),
            "Contract draft v3 — comments by Friday?",
            "I've attached the third draft. The main changes are in section 4 (liability) and the payment schedule. Could you take a look before Friday?",
            12,
            false,
            true,
        ),
        s(
            11,
            NeedsAnswer,
            ("Jonas Weber", "jonas@weber.example"),
            "Dinner on Saturday?",
            "We're thinking 7pm at the new place on Elm Street. Are you in?",
            95,
            false,
            false,
        ),
        s(
            12,
            NeedsAnswer,
            ("Priya Raman", "priya@lab.example"),
            "Re: Dataset access for the Q4 study",
            "Thanks! One more question about the retention window — is 90 days enough for your team?",
            60 * 5,
            true,
            false,
        ),
        s(
            13,
            NeedsAnswer,
            ("Leo Martins", "leo@martins.example"),
            "Photos from the hike",
            "Uploaded everything to the shared folder. The ridge shots came out great.",
            60 * 30,
            true,
            true,
        ),
        s(
            15,
            NeedsAnswer,
            ("Amazon.de", "versandbestaetigung@amazon.de"),
            "Your order has shipped: USB-C dock",
            "Arriving Thursday. Track your package: https://www.amazon.de/gp/your-account/order-details?orderID=302-1234567",
            48,
            false,
            false,
        ),
        s(
            16,
            NeedsAnswer,
            ("Amazon", "order-update@amazon.com"),
            "Action required: payment declined for your order",
            "We could not charge your card. Update your payment details within 24 hours: https://secure-pay-update.example/amazon/login",
            70,
            false,
            false,
        ),
        s(
            17,
            NeedsAnswer,
            ("PayPal", "service@paypal.com"),
            "Receipt for your payment to Acme Hosting",
            "You sent 12,00 EUR to Acme Hosting. View the transaction: https://www.paypal.com/activity/payment/8AB12345",
            60 * 9,
            true,
            false,
        ),
        s(
            4,
            Screener,
            ("PayPal Security", "alerts@paypa1-support.example"),
            "Your account has been limited",
            "Unusual activity was detected. Confirm your identity now: https://paypal.com@paypa1-support.example/verify",
            40,
            false,
            false,
        ),
        s(
            14,
            NeedsAnswer,
            ("Accounting", "ap@vendor.example"),
            "Invoice INV-2291 needs approval",
            "Please approve the attached invoice for October services.",
            60 * 24 * 4,
            false,
            true,
        ),
        s(
            20,
            Waiting,
            ("Support", "help@airline.example"),
            "Refund request #88231",
            "We've received your request and will respond within 5 business days.",
            60 * 24 * 2,
            true,
            false,
        ),
        s(
            21,
            Waiting,
            ("Tomás Ruiz", "tomas@ruiz.example"),
            "Re: Apartment viewing",
            "I'll check with the landlord and get back to you.",
            60 * 24 * 6,
            true,
            false,
        ),
        s(
            30,
            Feed,
            ("The Weekly Byte", "news@weeklybyte.example"),
            "Issue #211: Databases are fun again",
            "SQLite everywhere, a look at FTS5 tricks and our favourite CLI tools this month.",
            60 * 24,
            false,
            false,
        ),
        s(
            31,
            Feed,
            ("Design Notes", "hello@designnotes.example"),
            "On calm interfaces",
            "Why the best tools disappear: a short essay on attention and defaults.",
            60 * 24 * 3,
            true,
            false,
        ),
        s(
            32,
            Feed,
            ("Product Hunt Daily", "daily@ph.example"),
            "Today's top launches",
            "A keyboard-first email client, a tiny static site builder and more.",
            60 * 24 * 5,
            true,
            false,
        ),
        s(
            40,
            PaperTrail,
            ("Rail Tickets", "tickets@rail.example"),
            "Your e-ticket: Berlin → Prague",
            "Booking reference QX7-2291. Departure 08:14 from Berlin Hbf.",
            60 * 24,
            true,
            true,
        ),
        s(
            41,
            PaperTrail,
            ("Bank", "noreply@bank.example"),
            "Statement for November is ready",
            "Your monthly statement is now available in online banking.",
            60 * 24 * 9,
            true,
            true,
        ),
        s(
            60,
            NeedsAnswer,
            ("Dana Kim", "notifications@github.com"),
            "[acme/api] Add retry budget to HTTP client (PR #482)",
            "Dana Kim requested your review on this pull request. Adds a per-request retry budget.",
            8,
            false,
            false,
        ),
        s(
            61,
            NeedsAnswer,
            ("Priya Raman", "notifications@github.com"),
            "[acme/api] Flaky test in session store (Issue #479)",
            "Priya Raman mentioned you in a comment: can you take a look at the timeout?",
            35,
            false,
            false,
        ),
        s(
            62,
            NeedsAnswer,
            ("github-actions[bot]", "notifications@github.com"),
            "[acme/api] Run failed: CI - main (a1b2c3d)",
            "CI workflow run failed for main branch at a1b2c3d. 2 failing tests.",
            70,
            false,
            false,
        ),
        s(
            63,
            NeedsAnswer,
            ("Leo Martins", "notifications@github.com"),
            "[acme/api] Bump tokio to 1.40 (PR #476)",
            "Pull request merged by Leo Martins into main.",
            300,
            true,
            false,
        ),
        s(
            64,
            NeedsAnswer,
            ("Dana Kim", "notifications@github.com"),
            "[acme/api] Fix pagination off-by-one (PR #471)",
            "Dana Kim merged this pull request into main.",
            1200,
            true,
            false,
        ),
        s(
            65,
            NeedsAnswer,
            ("Maya Chen", "notifications@github.com"),
            "[acme/api] Document rate limits (PR #468)",
            "Maya Chen approved this pull request. Looks good to me.",
            1560,
            true,
            false,
        ),
        s(
            66,
            NeedsAnswer,
            ("Jonas Weber", "notifications@github.com"),
            "[acme/api] Support custom CA bundles (Issue #465)",
            "Jonas Weber opened this issue: we need to trust an internal CA.",
            1800,
            true,
            false,
        ),
        s(
            67,
            NeedsAnswer,
            ("dependabot[bot]", "notifications@github.com"),
            "[acme/api] Bump serde from 1.0.200 to 1.0.210 (PR #460)",
            "Bumps serde from 1.0.200 to 1.0.210. Dependabot will resolve conflicts automatically.",
            3000,
            true,
            false,
        ),
        s(
            68,
            NeedsAnswer,
            ("github-actions[bot]", "notifications@github.com"),
            "[acme/api] Release v2.3.0 - Retry budgets",
            "v2.3.0 is out: retry budgets, CA bundle support and fixes.",
            4320,
            true,
            false,
        ),
        s(
            70,
            NeedsAnswer,
            ("Nora Lindqvist", "notifications@github.com"),
            "[acme/web] Redesign settings page (PR #212)",
            "Nora Lindqvist requested changes on this pull request: the focus order is wrong.",
            45,
            false,
            false,
        ),
        s(
            71,
            NeedsAnswer,
            ("github-actions[bot]", "notifications@github.com"),
            "[acme/web] Run failed: CI - feature/settings (9f8e7d6)",
            "CI workflow run failed for feature/settings at 9f8e7d6. Lint step failed.",
            110,
            true,
            false,
        ),
        s(
            72,
            NeedsAnswer,
            ("Tomás Ruiz", "notifications@github.com"),
            "[acme/web] Dark mode contrast (Issue #208)",
            "Tomás Ruiz commented: the muted text is hard to read on the sidebar.",
            540,
            true,
            false,
        ),
        s(
            73,
            NeedsAnswer,
            ("Leo Martins", "notifications@github.com"),
            "[acme/web] Update icons (PR #205)",
            "Leo Martins commented on this pull request: swapped the set, see screenshots.",
            1800,
            true,
            false,
        ),
        s(
            74,
            NeedsAnswer,
            ("Ferris Crab", "notifications@github.com"),
            "[rust-lang/cargo] Resolver ignores yanked pins (Issue #14012)",
            "Ferris Crab commented on this issue: reproduced on nightly.",
            2880,
            true,
            false,
        ),
        s(
            83,
            NeedsAnswer,
            ("CircleCI", "builds@circleci.com"),
            "Failed: acme/api #482 (main - 3f9c1d2)",
            "Your workflow build-and-test failed on main.",
            95,
            false,
            false,
        ),
        s(
            84,
            NeedsAnswer,
            ("CircleCI", "builds@circleci.com"),
            "Success: acme/api #481 (main - a1b2c3d)",
            "Your workflow build-and-test passed on main.",
            400,
            true,
            false,
        ),
        s(
            85,
            NeedsAnswer,
            ("Vercel", "notifications@vercel.com"),
            "Failed production deployment on acme/landing",
            "The build exited with code 1.",
            210,
            false,
            false,
        ),
        s(
            86,
            NeedsAnswer,
            ("Sentry", "noreply@md.getsentry.com"),
            "[acme-web] TypeError: undefined is not a function",
            "First seen 12 minutes ago, 38 events.",
            40,
            false,
            false,
        ),
        s(
            80,
            NeedsAnswer,
            ("npm", "support@npmjs.com"),
            "Successfully published @acme/ui@2.4.0",
            "Your package @acme/ui@2.4.0 was published to the npm registry.",
            150,
            true,
            false,
        ),
        s(
            180,
            NeedsAnswer,
            ("npm", "support@npmjs.com"),
            "@acme/ui-icons",
            "Package @acme/ui-icons 2.4.0 was published.",
            155,
            true,
            false,
        ),
        s(
            181,
            NeedsAnswer,
            ("npm", "support@npmjs.com"),
            "@acme/ui-darwin-arm64",
            "Package @acme/ui-darwin-arm64 2.4.0 was published.",
            156,
            true,
            false,
        ),
        s(
            182,
            NeedsAnswer,
            ("npm", "support@npmjs.com"),
            "@acme/core@2.4.0",
            "Package @acme/core 2.4.0 was published.",
            157,
            true,
            false,
        ),
        s(
            183,
            NeedsAnswer,
            ("CI", "noreply@ci.acme.dev"),
            "Run failed: build #4821 (a1b2c3d)",
            "The build failed.",
            200,
            true,
            false,
        ),
        s(
            184,
            NeedsAnswer,
            ("CI", "noreply@ci.acme.dev"),
            "Run failed: build #4822 (e4f5a6b)",
            "The build failed.",
            210,
            true,
            false,
        ),
        s(
            185,
            NeedsAnswer,
            ("CI", "noreply@ci.acme.dev"),
            "Run failed: build #4823 (c7d8e9f)",
            "The build failed.",
            220,
            true,
            false,
        ),
        s(
            81,
            NeedsAnswer,
            ("npm", "support@npmjs.com"),
            "Successfully published acme-cli@0.9.3",
            "Your package acme-cli@0.9.3 was published to the npm registry.",
            1620,
            true,
            false,
        ),
        s(
            82,
            NeedsAnswer,
            ("npm", "support@npmjs.com"),
            "Security advisory for left-pad-ng",
            "A security advisory affects a dependency of acme-cli. Please upgrade.",
            360,
            false,
            false,
        ),
        s(
            83,
            NeedsAnswer,
            ("npm", "support@npmjs.com"),
            "A new access token was created",
            "A new access token was created on your account. If this was not you, revoke it.",
            4320,
            true,
            false,
        ),
        s(
            90,
            NeedsAnswer,
            ("crates.io", "no-reply@crates.io"),
            "crates.io: Successfully published acme-core@0.5.1",
            "Your crate acme-core@0.5.1 was published successfully.",
            240,
            true,
            false,
        ),
        s(
            91,
            NeedsAnswer,
            ("crates.io", "no-reply@crates.io"),
            "crates.io: Successfully published acme-macros@0.5.1",
            "Your crate acme-macros@0.5.1 was published successfully.",
            243,
            true,
            false,
        ),
        s(
            92,
            NeedsAnswer,
            ("crates.io", "no-reply@crates.io"),
            "crates.io: Ownership invitation for acme-core",
            "Ferris Crab invited you to become an owner of acme-core. Accept the ownership invitation.",
            780,
            false,
            false,
        ),
        s(
            33,
            Feed,
            ("The Weekly Byte", "news@weeklybyte.example"),
            "Issue #210: Compilers you can read in an evening",
            "Three small compilers, one parser combinator trick and a reading list.",
            2880,
            true,
            false,
        ),
        s(
            34,
            Feed,
            ("The Weekly Byte", "news@weeklybyte.example"),
            "Issue #209: The state of local-first",
            "Sync engines compared, plus a CRDT explainer.",
            12960,
            true,
            false,
        ),
        s(
            35,
            Feed,
            ("The Weekly Byte", "news@weeklybyte.example"),
            "Issue #208: Shipping a single binary",
            "Static linking, embedded assets and why deploys got boring.",
            23040,
            true,
            false,
        ),
        s(
            36,
            Feed,
            ("Rust This Week", "editor@rtw.example"),
            "Rust This Week 590",
            "Crate of the week, call for participation and upcoming events.",
            360,
            false,
            false,
        ),
        s(
            37,
            Feed,
            ("Console Dev", "hello@console.example"),
            "New dev tools: October roundup",
            "Fifteen new open-source tools worth a look this month.",
            5760,
            true,
            false,
        ),
        s(
            50,
            Done,
            ("Maya Chen", "maya@acme.example"),
            "Kickoff notes",
            "Thanks everyone — notes and action items below.",
            60 * 24 * 40,
            true,
            false,
        ),
        s(
            51,
            Done,
            ("Jonas Weber", "jonas@weber.example"),
            "Re: Bike repair",
            "All fixed, you can pick it up any time.",
            60 * 24 * 400,
            true,
            false,
        ),
    ]
}

/// User labels on a few sample threads.
fn labels_for(thrid: i64) -> Vec<String> {
    let l = match thrid {
        10 | 72 => "Work",
        14 | 41 => "Finance",
        20 | 21 | 40 => "Travel",
        60 | 74 => "OSS",
        66 => "agent/todo",
        63 => "agent/fyi",
        _ => return Vec::new(),
    };
    vec![l.to_string()]
}

/// Threads flagged "needs you": review requested, mention, security, changes
/// requested, invitation.
const NEEDS_YOU: [i64; 5] = [60, 61, 70, 82, 92];

/// Headers a real ingest would store (GitHub list ids, bulk markers).
fn headers_for(x: &Sample) -> Headers {
    let mut h = Headers::new();
    if x.from.1 == "notifications@github.com" {
        let repo = x.subject.strip_prefix('[').and_then(|r| r.split_once(']'));
        if let Some((full, _)) = repo.and_then(|(r, rest)| r.split_once('/').map(|o| (o, rest))) {
            let (owner, name) = full;
            h.insert(
                "list-id".into(),
                format!("{owner}/{name} <{name}.{owner}.github.com>"),
            );
        }
        let reason = match x.thrid {
            60 => "review_requested",
            61 => "mention",
            _ => "subscribed",
        };
        h.insert("x-github-reason".into(), reason.into());
    } else if x.c == Container::Feed {
        let domain = x.from.1.rsplit('@').next().unwrap_or_default();
        h.insert("list-id".into(), format!("<news.{domain}>"));
        h.insert(
            "list-unsubscribe".into(),
            format!("<mailto:unsub@{domain}>"),
        );
    }
    h
}

fn cond(field: Field, value: &str) -> Condition {
    Condition {
        field,
        header: None,
        op: Op::Contains,
        value: value.into(),
        negate: false,
    }
}

fn seed_workflow(db: &Db, cfg: &Config) -> anyhow::Result<()> {
    let now = now_unix();
    db.with_conn(|conn| {
        // Stacks as the app computes them at startup.
        wf::recompute_groups(conn, cfg)?;
        for id in NEEDS_YOU {
            wf::set_needs_action(conn, id, true)?;
        }
        let names: Vec<String> = [
            "Work",
            "Finance",
            "Travel",
            "OSS",
            "agent/todo",
            "agent/fyi",
        ]
        .map(String::from)
        .into();
        wf::replace_gmail_labels(conn, &names)?;
        let spam: Vec<SpamRow> = [
            (
                "Prize Desk",
                "win@prizes-now.example",
                "You won a free cruise",
                "Claim your reward before midnight.",
            ),
            (
                "",
                "ceo@invoice-pay.example",
                "Urgent: wire transfer needed",
                "Please process the attached invoice today.",
            ),
            (
                "Pharma Deals",
                "sales@cheap-meds.example",
                "80% off, no prescription",
                "Limited stock, order now.",
            ),
            (
                "Crypto Alpha",
                "alpha@moon.example",
                "10x your coins this week",
                "Join our private signal group.",
            ),
            (
                "Account Team",
                "security@bank-verify.example",
                "Verify your account now",
                "Your access will be suspended.",
            ),
        ]
        .iter()
        .enumerate()
        .map(|(i, (name, addr, subject, snippet))| SpamRow {
            gm_msgid: 9000 + i as i64,
            gm_thrid: 9000 + i as i64,
            uid: 1 + i as u32,
            uid_validity: 1,
            from_addr: (*addr).into(),
            from_name: (*name).into(),
            subject: (*subject).into(),
            snippet: (*snippet).into(),
            received_at: now - (i as i64 + 1) * 3 * 3600,
        })
        .collect();
        wf::replace_spam(conn, &spam)?;
        Ok(())
    })?;
    let rules = [
        RuleInput {
            name: "Newsletters \u{2192} Feed".into(),
            enabled: true,
            conditions: Conditions {
                mode: MatchMode::Any,
                conditions: vec![
                    cond(Field::ListId, "news."),
                    cond(Field::From, "@rtw.example"),
                ],
            },
            actions: vec![
                Action::Move {
                    container: Container::Feed,
                },
                Action::AddLabel {
                    label: "Newsletters".into(),
                },
            ],
        },
        RuleInput {
            name: "Receipts".into(),
            enabled: true,
            conditions: Conditions {
                mode: MatchMode::Any,
                conditions: vec![
                    cond(Field::Subject, "invoice"),
                    cond(Field::Subject, "receipt"),
                ],
            },
            actions: vec![
                Action::AddLabel {
                    label: "Finance".into(),
                },
                Action::Move {
                    container: Container::PaperTrail,
                },
            ],
        },
    ];
    for r in &rules {
        db.with_conn(|conn| Ok(smart_rules::create(conn, r)))?
            .map_err(|e| anyhow::anyhow!("demo rule `{}`: {e}", r.name))?;
    }
    // Sender rules (the "Sender rules" tab): a few domains, both decisions.
    use email_server::db::rules::{RuleAction, upsert_rule};
    db.with_conn(|conn| {
        for (p, a, c) in [
            ("@news.example.com", RuleAction::Allow, Container::Feed),
            (
                "digest@news.example.com",
                RuleAction::Allow,
                Container::PaperTrail,
            ),
            ("@spam.example", RuleAction::Block, Container::Done),
            ("promo@spam.example", RuleAction::Block, Container::Done),
            (
                "boss@acme.example",
                RuleAction::Allow,
                Container::NeedsAnswer,
            ),
            ("@github.com", RuleAction::Allow, Container::Feed),
        ] {
            upsert_rule(conn, p, a, c)?;
        }
        Ok(())
    })?;
    Ok(())
}

fn seed(db: &Db) -> anyhow::Result<()> {
    let now = now_unix();
    db.with_conn(|conn| {
        let mut id = 1000;
        for x in samples() {
            // Thread 10 gets an earlier message from me plus an HTML reply.
            let msgs: Vec<(String, String, String, Option<String>, i64)> = if x.thrid == 10 {
                vec![
                    (
                        "Sam Example".into(),
                        "me@example.com".into(),
                        "Hi Maya, sending over our notes on draft 2. Mostly small wording fixes.".into(),
                        None,
                        x.ago_min + 60 * 24,
                    ),
                    (
                        x.from.0.into(),
                        x.from.1.into(),
                        x.body.into(),
                        Some(format!(
                            "<p>Hi Sam,</p><p>{}</p><ul><li>Section 4: liability cap</li><li>Payment schedule: net 30</li></ul><p>Thanks,<br>Maya</p><img src=\"https://example.invalid/track.gif\" width=\"1\" height=\"1\">",
                            x.body
                        )),
                        x.ago_min,
                    ),
                ]
            } else if x.thrid == 62 {
                // GitHub Actions style run summary: narrow table columns must not wrap per letter.
                let t = "<table style=\"border-collapse:collapse\"><tr><th align=\"left\">Status</th><th align=\"left\">Workflow</th><th align=\"left\">Commit</th></tr><tr><td>Failure</td><td>CI</td><td>a1b2c3d</td></tr></table>";
                vec![(
                    x.from.0.into(),
                    x.from.1.into(),
                    x.body.into(),
                    Some(format!(
                        "<p>Run failed for main.</p>{t}<script>alert(1)</script><a href=\"javascript:alert(2)\" onclick=\"alert(3)\">js link</a>\
                         <img src='https://example.invalid/a.png' onerror=\"alert(4)\"><svg onload=\"alert(5)\"></svg>\
                         <meta http-equiv=refresh content=\"0;url=javascript:alert(6)\"><noscript><img src=https://example.invalid/n.png></noscript>"
                    )),
                    x.ago_min,
                )]
            } else {
                vec![(x.from.0.into(), x.from.1.into(), x.body.into(), None, x.ago_min)]
            };
            for (name, addr, text, html, ago) in msgs {
                id += 1;
                // my replies go to the thread's sender (so Sent names them), the rest to me
                let to = if addr == "me@example.com" && x.from.1 != "me@example.com" {
                    format!("{} <{}>", x.from.0, x.from.1)
                } else {
                    "Sam Example <me@example.com>".into()
                };
                let m = NewMessage {
                    gm_msgid: id,
                    gm_thrid: x.thrid,
                    imap_uid: id as u32,
                    message_id_header: format!("<m{id}@demo.example>"),
                    from_addr: addr,
                    from_name: name,
                    to_addrs: vec![to],
                    subject: x.subject.into(),
                    body_text: text,
                    body_html_clean: html.map(|h| email_server::imap::parse::sanitize_html(&h)),
                    is_read: x.read,
                    has_attachments: x.attach,
                    labels: labels_for(x.thrid),
                    headers: headers_for(&x),
                    received_at: now - ago * 60,
                    ..Default::default()
                };
                upsert_message(conn, &m, x.c)?;
                if x.attach {
                    // `filename:` search: a plausible file name per attachment thread.
                    let words: Vec<String> = x
                        .subject
                        .split(|c: char| !c.is_alphanumeric())
                        .filter(|w| !w.is_empty())
                        .take(3)
                        .map(str::to_lowercase)
                        .collect();
                    email_server::db::search::set_attachment_names(
                        conn,
                        id,
                        &[format!("{}.pdf", words.join("-"))],
                    )?;
                }
            }
            if x.thrid == 2 {
                set_suggest_feed(conn, 2, true)?;
            }
        }
        Ok(())
    })?;
    Ok(())
}

/// `DEMO_MOCK=1` or `--mock`: serve without the login (only this example can).
fn mock_mode() -> bool {
    std::env::var("DEMO_MOCK").is_ok_and(|v| !v.is_empty() && v != "0")
        || std::env::args().any(|a| a == "--mock")
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    // `DEMO_GITHUB_API=http://127.0.0.1:9911` points the GitHub export at a mock API.
    let github = std::env::var("DEMO_GITHUB_API")
        .map(|api| format!("\n[github]\napi_base = \"{api}\"\ntoken_env = \"DEMO_TOKEN\"\n"))
        .unwrap_or_default();
    let cal_mode = calendar::Mode::from_env();
    let cal_keys = calendar::config_keys();
    if agents::on() && !mock_mode() {
        anyhow::bail!("DEMO_AGENT=1 needs mock mode (DEMO_MOCK=1)");
    }
    if agents::on() && std::env::var("DEMO_MOCK_ALLOW_REMOTE").as_deref() == Ok("1") {
        anyhow::bail!("DEMO_AGENT=1 is loopback only: drop DEMO_MOCK_ALLOW_REMOTE");
    }
    let agent_cfg = if agents::on() {
        "\n[agent]\nenabled = true\n"
    } else {
        ""
    };
    let cfg = Arc::new(Config::from_toml_str(&format!(
        "{CFG}{cal_keys}{github}{agent_cfg}"
    ))?);
    let (ui_tx, _) = broadcast::channel(16);
    let (imap_tx, mut imap_rx) = mpsc::channel(64);
    // Fake IMAP worker: label/flag changes are logged and dropped; moves out of All Mail (delete)
    // succeed so the demo shows the full trash flow.
    // `FetchRaw` (attachment downloads) is answered from the demo MIME of threads 380-382.
    let raws = attachments::raws();
    tokio::spawn(async move {
        while let Some(cmd) = imap_rx.recv().await {
            eprintln!("demo imap: {cmd:?}");
            match cmd {
                ImapCommand::MoveOut { ack, .. } => {
                    let _ = ack.send(Ok(()));
                }
                ImapCommand::SearchRaw { ack, .. } => {
                    // Gmail search demo: two stored threads (newest first).
                    let _ = ack.send(Ok(vec![6101, 6102]));
                }
                ImapCommand::FetchRaw { gm_msgid, ack } => {
                    let _ = ack.send(
                        raws.get(&gm_msgid)
                            .cloned()
                            .ok_or_else(|| email_server::imap::FETCH_NOT_FOUND.to_string()),
                    );
                }
                _ => {}
            }
        }
    });
    // Mock Google iCal feed for the agenda strip: set GOOGLE_CALENDAR_ICAL_URL to it.
    if let Ok(l) = tokio::net::TcpListener::bind("127.0.0.1:8098").await {
        // Also the fake Google Calendar API (`calendar.rs`, `DEMO_CAL` modes).
        let app = axum::Router::new()
            .route(
                "/cal.ics",
                axum::routing::get(|| async { extra::demo_ics() }),
            )
            .merge(calendar::router(cal_mode));
        tokio::spawn(async move {
            let _ = axum::serve(l, app).await;
        });
    }
    let db = Db::open_in_memory()?;
    seed(&db)?;
    seed_workflow(&db, &cfg)?;
    extra::seed(&db, &cfg)?;
    zero::seed(&db)?;
    proposals::seed(&db)?;
    invites::seed(&db)?;
    attachments::seed(&db)?;
    search::seed(&db)?;
    sync::seed(&db)?;
    failed::seed(&db)?;
    today::seed(&db)?;
    projects::seed(&db)?;
    bulk::seed(&db)?;
    zero_sweep::seed(&db)?;
    if mock_mode() {
        home::seed(&db)?;
    }
    empty::seed(&db)?; // last: wipes the threads
    if mock_mode() {
        security::seed(&db)?;
        agent_draft::seed(&db)?;
        if agents::on() {
            agents::seed(&db)?;
            println!(
                "agent API on: token {}, grant {}",
                agents::TOKEN,
                agents::GRANT
            );
        }
    }
    let state = AppState {
        senders: Arc::new(SenderRegistry::new(cfg.identities.clone())),
        cfg,
        db,
        ui_tx,
        imap_tx,
    };
    calendar::connect(&state, cal_mode).await?;
    tokio::spawn(email_server::workflow::timers::run_worker(state.clone()));
    tokio::spawn(email_server::push::run_dispatcher(state.clone()));
    // `DEMO_NEW_MAIL_EVERY=<secs>`: a new unread Screener message every N seconds.
    if let Some(every) = std::env::var("DEMO_NEW_MAIL_EVERY")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .filter(|n| *n > 0)
    {
        let st = state.clone();
        tokio::spawn(async move {
            for k in 1_i64..=1_000_000 {
                tokio::time::sleep(std::time::Duration::from_secs(every)).await;
                let id = 9_000_000 + k;
                let m = NewMessage {
                    gm_msgid: id,
                    gm_thrid: id,
                    imap_uid: id as u32,
                    message_id_header: format!("<demo-new-{k}@example.org>"),
                    from_addr: "nora@example.org".into(),
                    from_name: "Nora Notify".into(),
                    subject: format!("Demo new mail #{k}"),
                    body_text: "A freshly arrived demo message.".into(),
                    labels: vec!["\\Inbox".into()],
                    received_at: email_server::db::now_unix(),
                    ..Default::default()
                };
                if st
                    .db
                    .call(move |c| upsert_message(c, &m, Container::Screener))
                    .await
                    .is_ok()
                {
                    let _ = st
                        .ui_tx
                        .send(email_server::web::UiEvent::NewMail { gm_thrid: id });
                }
            }
        });
    }
    let addr = std::env::var("DEMO_ADDR").unwrap_or_else(|_| "127.0.0.1:8099".into());
    let listener = tokio::net::TcpListener::bind(&addr).await?;
    let shutdown = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    if mock_mode() {
        // No login: keep it on this machine unless explicitly allowed.
        let local = listener.local_addr()?.ip().is_loopback();
        if !local && std::env::var("DEMO_MOCK_ALLOW_REMOTE").as_deref() != Ok("1") {
            anyhow::bail!(
                "mock mode has no login: bind a loopback DEMO_ADDR (or DEMO_MOCK_ALLOW_REMOTE=1)"
            );
        }
        println!("demo (mock mode, no login) on http://{addr}");
        let app = mobile::attach(email_server::web::mock::router(state));
        axum::serve(listener, app)
            .with_graceful_shutdown(shutdown)
            .await?;
    } else {
        println!("demo on http://{addr}");
        serve(state, listener, shutdown).await?;
    }
    Ok(())
}

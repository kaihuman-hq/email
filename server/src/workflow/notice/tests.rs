use super::*;
use crate::workflow::{Facts, Headers};

fn of(from: &str, subject: &str, headers: &Headers) -> Option<Kind> {
    kind(&Facts {
        from_addr: from,
        subject,
        body: "",
        headers,
        bulk_hint: false,
    })
}

const BOT: &str = "noreply@shop.example";

#[test]
fn table_of_subjects() {
    use Kind::*;
    let none = Headers::new();
    #[rustfmt::skip]
    let cases: &[(&str, &str, Option<Kind>)] = &[
        // code
        (BOT, "Your verification code is 482913", Some(Code)),
        (BOT, "Dein Bestätigungscode: 318204", Some(Code)),
        (BOT, "Your login code for Example", Some(Code)),
        (BOT, "123456 is your Example code", Some(Code)),
        (BOT, "Ihr Sicherheitscode lautet 4711", Some(Code)),
        (BOT, "Your one-time password", Some(Code)),
        (BOT, "Code: 99812", Some(Code)),
        (BOT, "Your sign-in link for Notion", Some(Code)),
        // security
        (BOT, "Neue Anmeldung bei Bitpanda", Some(Security)),
        (BOT, "New sign-in to your account", Some(Security)),
        (BOT, "New login from Chrome on Mac", Some(Security)),
        (BOT, "Your password was changed", Some(Security)),
        (BOT, "Dein Passwort wurde geändert", Some(Security)),
        (BOT, "Passwort geändert", Some(Security)),
        // ci
        ("notifications@github.com", "[acme/app] Run failed: CI - main (a1b2c3d)", Some(Ci)),
        ("notifications@github.com", "[acme/app] Run succeeded: CI - main (d4e5f6a)", Some(Ci)),
        ("builds@ci.example", "Build #42 passed", Some(Ci)),
        ("noreply@vercel.com", "Deployment failed for acme-web", Some(Ci)),
        ("alerts@gitlab.example", "Pipeline fixed for main", Some(Ci)),
        // shipping
        (BOT, "Deine Bestellung wurde versandt", Some(Shipping)),
        (BOT, "Your order has shipped", Some(Shipping)),
        (BOT, "Out for delivery: your package", Some(Shipping)),
        (BOT, "Your parcel was delivered", Some(Shipping)),
        (BOT, "Ihre Sendung wurde zugestellt", Some(Shipping)),
        (BOT, "Zustellung heute zwischen 10 und 12 Uhr", Some(Shipping)),
        // order
        (BOT, "Deine Bestellung 4471002 wurde storniert", Some(Order)),
        (BOT, "Order confirmed: #A-2231", Some(Order)),
        (BOT, "Your order #4471 has been cancelled", Some(Order)),
        (BOT, "Bestellbestätigung Nr. 55120", Some(Order)),
        // receipt
        (BOT, "Your receipt from Acme Hosting #1042", Some(Receipt)),
        (BOT, "Invoice INV-2231 for December", Some(Receipt)),
        (BOT, "Ihre Rechnung vom 01.12.2026", Some(Receipt)),
        (BOT, "Payment received", Some(Receipt)),
        (BOT, "Zahlungsbestätigung", Some(Receipt)),
        (BOT, "Deine Quittung", Some(Receipt)),
        (BOT, "Your payment failed", Some(Receipt)),
        // negatives: automated mail that is no notice
        (BOT, "Build better habits in 2027", None),
        (BOT, "Top 7 posts this week", None),
        ("notifications@github.com", "[acme/app] Fix the login form (#12)", None),
        ("notifications@github.com", "[acme/app] Code review requested (#14)", None),
        (BOT, "20% Rabattcode nur heute", None),
    ];
    let mut bad = Vec::new();
    for (from, subject, want) in cases {
        let got = of(from, subject, &none);
        if got != *want {
            bad.push(format!("{subject:?}: got {got:?}, want {want:?}"));
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
    assert!(cases.len() >= 30);
}

#[test]
fn people_never_get_a_kind() {
    let none = Headers::new();
    for s in [
        "Your receipt from the dinner",
        "Invoice for the website job",
        "Deine Bestellung ist da",
        "The build failed again, can you look?",
        "My code is 1234, call me",
        "Neue Anmeldung im Verein",
    ] {
        assert_eq!(of("mia@friends.example", s, &none), None, "{s}");
    }
}

#[test]
fn newsletters_are_classified_only_by_notice_words() {
    let mut h = Headers::new();
    h.insert("list-id".into(), "<news.example>".into());
    assert_eq!(
        of("anna@news.example", "Ten CSS tricks you missed", &h),
        None
    );
    assert_eq!(
        of("anna@news.example", "Your invoice for December", &h),
        Some(Kind::Receipt)
    );
}

#[test]
fn github_ci_activity_header_is_ci() {
    let mut h = Headers::new();
    h.insert("x-github-reason".into(), "ci_activity".into());
    assert_eq!(
        of(
            "notifications@github.com",
            "[o/r] Run cancelled: CI - main",
            &h
        ),
        Some(Kind::Ci)
    );
}

#[test]
fn ci_ok_reads_the_subject() {
    for (s, want) in [
        ("[acme/app] Run failed: CI - main (a1b2c3d)", Some(false)),
        ("[acme/app] Run succeeded: CI - main", Some(true)),
        ("Build #42 passed", Some(true)),
        ("Build fixed", Some(true)),
        ("Pipeline is still failing", Some(false)),
        ("Build broken on main", Some(false)),
        ("Deploy erfolgreich", Some(true)),
        ("Build success", Some(true)),
        ("Run cancelled: CI", None),
        ("Weekly digest", None),
    ] {
        assert_eq!(ci_ok(s), want, "{s}");
    }
}

#[test]
fn demo_fixture_senders_classify_as_the_fixture_says() {
    use Kind::*;
    let none = Headers::new();
    let mut gh = Headers::new();
    gh.insert("list-id".into(), "acme/app <app.acme.github.com>".into());
    let stripe = "noreply@stripe.com";
    let bp = "no-reply@bitpanda.com";
    let mm = "noreply@mediamarkt.de";
    let accounts = "no-reply@accounts.example";
    let github = "notifications@github.com";
    #[rustfmt::skip]
    let cases: &[(&str, &str, &Headers, Kind)] = &[
        (stripe, "Your receipt from Acme Hosting #1042", &none, Receipt),
        (stripe, "Your receipt from Notion #7713", &none, Receipt),
        (bp, "Deine Sparplan-Ausführung war erfolgreich", &none, Receipt),
        (bp, "Neue Anmeldung bei Bitpanda", &none, Security),
        (bp, "Deine Einzahlung ist eingegangen", &none, Receipt),
        (mm, "Deine Bestellung 4471002 wurde storniert", &none, Order),
        (mm, "Deine Bestellung wurde versandt", &none, Shipping),
        (mm, "Dein Bestätigungscode: 318204", &none, Code),
        (github, "[acme/app] Run failed: CI - main (a1b2c3d)", &gh, Ci),
        (github, "[acme/app] Run succeeded: CI - main (d4e5f6a)", &gh, Ci),
        (accounts, "Your verification code is 482913", &none, Code),
    ];
    for (from, subject, h, want) in cases {
        assert_eq!(of(from, subject, h), Some(*want), "{subject}");
    }
}

#[test]
fn account_and_review_kinds() {
    use Kind::*;
    let none = Headers::new();
    #[rustfmt::skip]
    let cases: &[(&str, &str, Option<Kind>)] = &[
        ("googleplay-noreply@google.com", "Your Google One subscription will be canceled", Some(Account)),
        ("googleplay-noreply@google.com", "Your introductory price for Google One will end on Dec 31, 2026", Some(Account)),
        ("googleone-noreply@google.com", " You’ve canceled your Google AI Pro plan", Some(Account)),
        (BOT, "Dein Abo wurde verlängert", Some(Account)),
        (BOT, "Your free trial ends in 3 days", Some(Account)),
        (BOT, "Bestätigung deiner Kündigung", Some(Account)),
        ("no-reply@vinted.de", "Bewerte jetzt deinen Verkäufer!", Some(Review)),
        (BOT, "How did we do?", Some(Review)),
        (BOT, "Rate your recent order", Some(Review)),
        (BOT, "Kurze Umfrage zu deinem Einkauf", Some(Review)),
        // not enough on its own
        (BOT, "Weekly review of your account activity", None),
        (BOT, "Thanks for the feedback", None),
        // people never get a kind
        ("anna@example.com", "Your subscription question", None),
    ];
    for (from, subject, want) in cases {
        assert_eq!(of(from, subject, &none), *want, "{subject}");
    }
    let gh = crate::workflow::collect_headers([("X-GitHub-Reason", "review_requested")]);
    assert_eq!(
        of(
            "notifications@github.com",
            "Please rate the PR [acme/app]",
            &gh
        ),
        None
    );
}

fn role(from: &str, subject: &str) -> Option<Kind> {
    role_transactional(&Facts {
        from_addr: from,
        subject,
        body: "",
        headers: &Headers::new(),
        bulk_hint: false,
    })
}

#[test]
fn role_addresses_with_transactional_subjects() {
    use Kind::*;
    let stripe = "invoice+statements+acct_1S3BsPGpq0WepmXQ@stripe.com";
    assert_eq!(
        role(
            stripe,
            "Your receipt from NOVASCENT PRIVATE LIMITED #2057-1076"
        ),
        Some(Receipt)
    );
    assert_eq!(
        role(
            "info@wir-machen-druck.de",
            "Ihre Bestellung 392741-85 befindet sich in der Produktion"
        ),
        Some(Order)
    );
    assert_eq!(
        role("orders@shop.example", "Your order has shipped"),
        Some(Shipping)
    );
    // A reply is a conversation, even from a role address.
    assert_eq!(
        role("info@wir-machen-druck.de", "Re: Ihre Bestellung 392741"),
        None
    );
    assert_eq!(
        role("info@wir-machen-druck.de", "AW: Rechnung 2026-12"),
        None
    );
    // A person's address: never, whatever the subject.
    assert_eq!(role("anna@example.com", "Invoice for March"), None);
    // A role address without a transactional subject: left alone.
    assert_eq!(
        role("info@example.com", "Quick question about your talk"),
        None
    );
}

fn stranger(subject: &str) -> Option<Kind> {
    stranger_notice(&Facts {
        from_addr: "support@service.example",
        subject,
        body: "",
        headers: &Headers::new(),
        bulk_hint: false,
    })
}

#[test]
fn stranger_notices_cover_terms_and_orders_but_not_replies_or_chat() {
    use Kind::*;
    assert_eq!(
        stranger("We're updating our Terms of Service, effective January 28"),
        Some(Account)
    );
    assert_eq!(
        stranger("Vertragsupdate: Du musst nichts tun"),
        Some(Account)
    );
    assert_eq!(stranger("Änderung unserer AGB"), Some(Account));
    assert_eq!(stranger("Your order has shipped"), Some(Shipping));
    assert_eq!(stranger("Re: Your order has shipped"), None);
    assert_eq!(stranger("Quick question about your project"), None);
    assert_eq!(stranger("Lunch next week?"), None);
}

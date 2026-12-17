//! Sweep page markup (zero plan WP-D): roles, data attributes the browser reads, setup and end cards.

use email_server::web::sweep_templates::{head_text, page};
use email_server::zero::sweep::{
    Act, Action, Avatar, Batch, RuleAct, RuleHint, Sample, Setup, Source, Sweep,
};

fn batch(id: &str, ids: &[&str]) -> Batch {
    let mut mv = Act::new(Action::Move);
    mv.to = Some("feed".into());
    Batch {
        id: id.into(),
        source: Source::Notice,
        title: "Stripe".into(),
        count: ids.len() as i64,
        unread: 1,
        why: "2 of 2 unopened".into(),
        ids: ids.iter().map(|s| s.to_string()).collect(),
        sample: vec![Sample {
            id: ids[0].into(),
            subject: "Your receipt".into(),
            at: 1_765_900_000,
        }],
        avatar: Some(Avatar {
            addr: "noreply@stripe.com".into(),
            name: "Stripe".into(),
        }),
        suggest: mv.clone(),
        alts: vec![mv, Act::new(Action::Done), Act::new(Action::Delete)],
        rule: Some(RuleHint {
            key: "from:noreply@stripe.com".into(),
            text: "Always send Stripe to Feed".into(),
            action: RuleAct::Move {
                container: "feed".into(),
            },
        }),
    }
}

#[test]
fn batches_render_as_a_listbox_with_the_data_the_browser_reads() {
    let sw = Sweep {
        batches: vec![
            batch("notice:from:noreply@stripe.com", &["101", "102"]),
            batch("rest", &["103"]),
        ],
        setup: Setup::default(),
        total: 3,
        est_seconds: 30,
    };
    let h = page(&sw, &[], 1_766_000_000).into_string();
    assert!(
        h.contains(r#"<section class="sweep" id="sweep" data-view="sweep">"#),
        "{h}"
    );
    assert!(h.contains(r#"role="listbox""#));
    assert_eq!(h.matches(r#"role="option""#).count(), 2);
    assert!(h.contains(r#"data-batch="notice:from:noreply@stripe.com""#));
    assert!(h.contains(r#"data-ids="101,102""#));
    assert!(h.contains(r#"data-suggest="{&quot;action&quot;:&quot;move&quot;,&quot;to&quot;:&quot;feed&quot;}""#), "{h}");
    // Suggested action first (lime), the duplicate alt is dropped, the others carry their key.
    assert_eq!(
        h.matches("Move to Feed").count(),
        2,
        "one primary per batch, no duplicate alt"
    );
    assert!(h.contains(r#"data-sweep-act="suggest""#));
    assert!(h.contains(r#"data-sweep-act="done""#) && h.contains(r#"data-sweep-act="delete""#));
    assert!(h.contains(r#"data-sweep-act="keep""#));
    assert!(
        h.contains(
            r#"class="sb-rule-on" type="checkbox" checked data-rule-key="from:noreply@stripe.com""#
        ),
        "{h}"
    );
    assert!(h.contains(&head_text(2, 3, 30)));
    assert!(h.contains(r#"id="sweep-end-tpl""#));
    assert!(!h.contains("sweep-setup"));
}

#[test]
fn empty_sweep_shows_the_end_card_and_setup_when_offered() {
    let sw = Sweep {
        setup: Setup {
            notice_rules: true,
            feed_expire: true,
        },
        ..Sweep::default()
    };
    let h = page(&sw, &[], 0).into_string();
    assert!(!h.contains("sweep-batches\""));
    assert!(h.contains("sweep-end"));
    assert!(h.contains(r#"hx-post="/sweep/setup""#));
    assert!(h.contains(r#"name="notice_rules" value="code""#));
    assert!(h.contains(r#"name="feed_expire_days" value="7""#));
}

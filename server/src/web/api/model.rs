//! JSON shapes of `/api/v1` (plan `docs/plans/mobile-plan.md`, section 3). The app's copy is
//! `mobile/src/api/types.ts`; change both together.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Ids travel as decimal strings.
pub type Id = String;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Tile {
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hue: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub svc: Option<String>,
    /// `hi` / `mid` / `lo` / `me`.
    pub ring: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Who {
    pub name: String,
    pub addr: String,
    pub mine: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tile: Option<Tile>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct State {
    pub todo: bool,
    pub aside: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snoozed_until: Option<i64>,
    pub muted: bool,
    /// Follow-up reminder (v2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remind_at: Option<i64>,
    /// `YYYY-MM-DD` of the earliest `Delete/<date>` label (v2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delete_on: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StackRef {
    pub key: String,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Thread {
    pub id: Id,
    pub subject: String,
    pub snippet: String,
    pub at: i64,
    pub unread: bool,
    pub n: i64,
    pub container: String,
    pub from: Who,
    pub att: bool,
    pub needs: bool,
    pub labels: Vec<String>,
    pub state: State,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stack: Option<StackRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub excerpt: Option<String>,
    /// Project names (v2); omitted when empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub projects: Vec<String>,
    /// Sent view only: recipients (To, then Cc) of my newest message in the thread; omitted
    /// elsewhere.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub to: Vec<Who>,
    /// Developer notification details (GitHub, npm, crates.io; desktop `.ref` + status chip).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dev: Option<Dev>,
    /// Sender category id (`dev`, `finance`, ...), manual or automatic.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    /// Link check: why this sender deserves a second look ("Double-check").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub warn: Option<String>,
    /// Calendar invite in the newest message (row chip).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub invite: Option<RowInvite>,
}

/// A developer notification, parsed from sender, subject and snippet (`templates::devmail`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Dev {
    /// `github` / `npm` / `crates`.
    pub source: String,
    /// `owner/repo` (GitHub).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repo: Option<String>,
    /// `pr` / `issue` / `ci` / `release` / `security` / `package` / `account` / `other`.
    pub kind: String,
    /// `open` / `merged` / `closed` / `failed` / `passed` / `info`.
    pub status: String,
    /// `#482`, a commit, `v1.2.0`, a package version.
    #[serde(rename = "ref", default, skip_serializing_if = "Option::is_none")]
    pub reference: Option<String>,
    /// Subject without the repo / ref decoration.
    pub title: String,
    /// Attention wording ("Review requested", "CI failed").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub needs: Option<String>,
    /// Status chip text ("Merged", "Published").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status_label: Option<String>,
}

/// Row chip of an invite: `kind` = `invite` / `update` / `cancelled` / `reply`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RowInvite {
    pub kind: String,
    /// Server-formatted start ("Thu 10 Dec 14:00"); absent when unknown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub when: Option<String>,
    /// My answer, or the attendee's in a reply: `yes` / `maybe` / `no`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answer: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Stack {
    pub key: String,
    pub title: String,
    pub kind: String,
    pub n: i64,
    pub unread: i64,
    pub at: i64,
    #[serde(serialize_with = "tagged")]
    pub newest: Thread,
}

/// A thread outside an [`Item`] still says `t: "thread"` (stack `newest`, search, thread doc).
#[derive(Serialize)]
#[serde(tag = "t", rename_all = "lowercase")]
enum TaggedRef<'a> {
    Thread(&'a Thread),
}

fn tagged<S: serde::Serializer>(t: &Thread, s: S) -> Result<S::Ok, S::Error> {
    TaggedRef::Thread(t).serialize(s)
}

fn tagged_vec<S: serde::Serializer>(v: &[Thread], s: S) -> Result<S::Ok, S::Error> {
    s.collect_seq(v.iter().map(TaggedRef::Thread))
}

/// A list entry, tagged `t`: `thread` or `stack`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "lowercase")]
pub enum Item {
    Thread(Thread),
    Stack(Stack),
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Count {
    pub total: i64,
    pub unread: i64,
}

pub type Counts = BTreeMap<String, Count>;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Zero {
    pub streak: i64,
    pub best: i64,
    pub done_today: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sync {
    pub backfill_done: bool,
    pub stored: i64,
    pub last_at: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScreenerBox {
    pub senders: i64,
    pub tiles: Vec<Tile>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgendaItem {
    pub start: i64,
    pub end: i64,
    pub all_day: bool,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub r#where: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Section {
    /// `needs-you` / `todo` / `due` / `stale` / `problems`.
    pub key: String,
    pub title: String,
    pub total: i64,
    pub items: Vec<Item>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<BTreeMap<String, String>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Home {
    pub open: i64,
    pub needs_you: i64,
    pub handled_today: i64,
    pub counts: Counts,
    pub zero: Zero,
    pub sync: Sync,
    pub screener: ScreenerBox,
    pub agenda: Vec<AgendaItem>,
    pub sections: Vec<Section>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_wake: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ListPage {
    pub items: Vec<Item>,
    pub next: Option<String>,
    pub asof: String,
    pub total: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Sender {
    pub addr: String,
    pub name: String,
    pub domain: String,
    pub n: i64,
    pub subjects: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub warn: Option<String>,
    pub tile: Tile,
    pub thread_ids: Vec<Id>,
    /// Suggested destination of the newest thread (zero plan F5): a container string.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suggest: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Att {
    pub n: i64,
    pub name: String,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Msg {
    pub id: Id,
    pub from: Who,
    pub to: Vec<String>,
    pub cc: Vec<String>,
    pub at: i64,
    pub read: bool,
    pub text: String,
    pub has_html: bool,
    pub show_html: bool,
    pub blocked_images: bool,
    pub trackers: Vec<String>,
    pub attachments: Vec<Att>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReplyHint {
    pub from: String,
    pub to: Vec<String>,
    pub cc: Vec<String>,
    pub subject: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ThreadDoc {
    #[serde(serialize_with = "tagged")]
    pub thread: Thread,
    pub messages: Vec<Msg>,
    pub reply: ReplyHint,
    /// The thread offers an unsubscribe method (v2).
    #[serde(default)]
    pub unsub: bool,
    /// Calendar invite of the thread (v2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub invite: Option<Invite>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Identity {
    pub addr: String,
    pub name: String,
    pub via: String,
    pub default: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signature: Option<String>,
}

/// One action; the app posts `undo` lists back unchanged.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Op {
    Done {
        ids: Vec<Id>,
    },
    Trash {
        ids: Vec<Id>,
    },
    Untrash {
        ids: Vec<Id>,
    },
    Read {
        ids: Vec<Id>,
    },
    Unread {
        ids: Vec<Id>,
    },
    Unsnooze {
        ids: Vec<Id>,
    },
    Move {
        ids: Vec<Id>,
        to: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        always: Option<bool>,
    },
    Snooze {
        ids: Vec<Id>,
        until: i64,
    },
    Todo {
        ids: Vec<Id>,
        on: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        prev: Option<String>,
    },
    Aside {
        ids: Vec<Id>,
        on: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        prev: Option<String>,
    },
    Screen {
        addr: String,
        decision: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        target: Option<String>,
    },
    StackDone {
        key: String,
        from: String,
    },
    StackTrash {
        key: String,
        from: String,
    },
    Mute {
        ids: Vec<Id>,
        on: bool,
    },
    Needs {
        ids: Vec<Id>,
        on: bool,
    },
    /// Reminder at `at` (unix seconds); `0` clears it.
    Remind {
        ids: Vec<Id>,
        at: i64,
    },
    Label {
        ids: Vec<Id>,
        add: Vec<String>,
        remove: Vec<String>,
    },
    Project {
        ids: Vec<Id>,
        add: Vec<String>,
        remove: Vec<String>,
    },
    /// `days` 0 cancels; `restore` (`YYYY-MM-DD`, undo only) puts that date back.
    DeleteAfter {
        ids: Vec<Id>,
        days: i64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        restore: Option<String>,
    },
    Spam {
        ids: Vec<Id>,
    },
    NotSpam {
        ids: Vec<Id>,
    },
    StackMove {
        key: String,
        from: String,
        to: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        always: Option<bool>,
    },
    /// Sweep act on `ids ∩ batch` (zero plan F1; result carries `done` and `rule_id`).
    Sweep(crate::zero::sweep::SweepAct),
    /// Undo of a `sweep` op: the `undo` value it handed back, unchanged.
    SweepUndo {
        undo: serde_json::Value,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OpResult {
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub undo: Option<Vec<Op>>,
    /// Rule suggestion this op earned (ops done / trash / move; zero plan F2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suggest: Option<crate::zero::suggest::Suggestion>,
    /// Op `sweep`: the threads acted on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub done: Option<Vec<Id>>,
    /// Op `sweep`: the smart rule saved with the act.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rule_id: Option<i64>,
    /// Op `sweep` `unsub_delete`: the unsubscribe failed, nothing was deleted.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unsub_failed: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ActionsIn {
    pub ops: Vec<Op>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ActionsOut {
    pub results: Vec<OpResult>,
    pub counts: Counts,
    pub open: i64,
    pub needs_you: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SendIn {
    pub from: String,
    pub to: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cc: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bcc: Option<Vec<String>>,
    pub subject: String,
    pub body: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread: Option<Id>,
    /// `new` / `reply` / `reply_all` / `forward` (forward re-attaches the original's files).
    pub mode: String,
    /// `below` / `none`.
    pub quote: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uploads: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub draft_key: Option<String>,
    pub tzo: i64,
    /// Unix seconds: send later (a scheduled outbox row); absent = now.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub send_at: Option<i64>,
    /// `stay` / `done` / `waiting` for the replied-to thread; absent = the `after_send` pref.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<String>,
    /// Existing project the sent mail's conversation joins.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    /// Failed outbox row this mail replaces ("Edit and resend"); undo puts it back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resend_of: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SendOut {
    pub outbox_id: String,
    pub undo_until: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub moved_to: Option<String>,
    /// Scheduled sends only: when the mail goes out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub send_at: Option<i64>,
}

/// `GET /api/v1/config`: what the app needs to offer the triage actions.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Config {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kaihuman_url: Option<String>,
    pub calendar: bool,
    /// `important` / `all`.
    pub notify_scope: String,
    pub categories: Vec<ConfigCategory>,
    pub delete_after_days: Vec<u32>,
    pub labels: Vec<ConfigLabel>,
    /// `[dev] label`: an app label, hidden from label pickers (`is_app_label`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dev_label: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConfigCategory {
    pub id: String,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConfigLabel {
    pub name: String,
    pub hue: u32,
    pub n: i64,
    pub unread: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ErrorBody {
    pub error: ErrorDetail,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ErrorDetail {
    pub code: String,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SenderList {
    pub senders: Vec<Sender>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IdentityList {
    pub identities: Vec<Identity>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SearchOut {
    #[serde(serialize_with = "tagged_vec")]
    pub items: Vec<Thread>,
    pub next: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub did_you_mean: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notice: Option<String>,
}

/// Where an action moved the thread (RSVP -> Done). `null` in the answer when nothing moved;
/// the undo is a plain move back to `from` (no rule).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Moved {
    pub from: crate::db::Container,
    pub to: crate::db::Container,
}

/// Calendar invite of a thread (`ThreadDoc.invite`, v2). `start` / `end` are unix seconds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Invite {
    pub title: String,
    pub start: i64,
    pub end: i64,
    pub all_day: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub r#where: Option<String>,
    /// `yes` / `maybe` / `no`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answer: Option<String>,
    pub cancelled: bool,
    pub can_answer: bool,
}

/// One row of `GET /agenda` (v2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgendaEntry {
    pub id: String,
    pub start: i64,
    pub end: i64,
    pub all_day: bool,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub r#where: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answer: Option<String>,
}

/// `GET /agenda?tzo=&days=` (v2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Agenda {
    pub connected: bool,
    pub items: Vec<AgendaEntry>,
}

/// `POST /threads/{id}/rsvp` body: `answer` = `yes` / `maybe` / `no`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RsvpIn {
    pub answer: String,
}

/// `POST /threads/{id}/rsvp` answer; `via` = `calendar` / `mail`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RsvpOut {
    pub answer: String,
    pub via: String,
    pub moved: Option<Moved>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::de::DeserializeOwned;
    use serde_json::{Value, json};

    /// Parses the plan's JSON into the shape and back: the output must equal the input.
    fn rt<T: DeserializeOwned + Serialize>(v: Value) -> T {
        let t: T = serde_json::from_value(v.clone()).expect("parse");
        assert_eq!(serde_json::to_value(&t).expect("ser"), v);
        t
    }

    fn who() -> Value {
        json!({"name":"Ann","addr":"ann@x.example","mine":false,
               "tile":{"text":"A","hue":210,"svc":"github","ring":"hi"}})
    }

    fn thread() -> Value {
        json!({"id":"42","subject":"Hi","snippet":"hello","at":1700000000,"unread":true,"n":3,
               "container":"needs-answer","from":who(),"att":false,"needs":true,
               "labels":["Work"],
               "state":{"todo":false,"aside":true,"snoozed_until":1700001000,"muted":false},
               "stack":{"key":"github","title":"GitHub"},"excerpt":"a <mark>b</mark>"})
    }

    #[test]
    fn id_who_tile_state() {
        rt::<Who>(who());
        rt::<Who>(json!({"name":"","addr":"a@b.example","mine":true}));
        rt::<Tile>(json!({"text":"M","ring":"me"}));
        rt::<State>(json!({"todo":false,"aside":false,"muted":true}));
    }

    #[test]
    fn thread_and_stack_items() {
        rt::<Thread>(thread());
        let mut bare = thread();
        for k in ["stack", "excerpt"] {
            bare.as_object_mut().unwrap().remove(k);
        }
        rt::<Thread>(bare);
        let mut item = thread();
        item["t"] = json!("thread");
        assert!(matches!(rt::<Item>(item.clone()), Item::Thread(_)));
        let stack = json!({"t":"stack","key":"github","title":"GitHub","kind":"github","n":5,
                           "unread":2,"at":1700000000,"newest":item});
        assert!(matches!(rt::<Item>(stack), Item::Stack(_)));
    }

    #[test]
    fn counts_and_home() {
        rt::<Counts>(json!({"needs-answer":{"total":4,"unread":1},"feed":{"total":0,"unread":0}}));
        let mut item = thread();
        item["t"] = json!("thread");
        rt::<Home>(json!({
            "open":9,"needs_you":2,"handled_today":3,
            "counts":{"done":{"total":1,"unread":0}},
            "zero":{"streak":4,"best":9,"done_today":false},
            "sync":{"backfill_done":true,"stored":100,"last_at":1700000000},
            "screener":{"senders":2,"tiles":[{"text":"A","ring":"lo"}]},
            "agenda":[{"start":1,"end":2,"all_day":false,"title":"Lunch","where":"Cafe"}],
            "sections":[{"key":"due","title":"Due today","total":1,"items":[item],
                         "notes":{"42":"wakes 14:00"}}],
            "next_wake":1700003600}));
    }

    #[test]
    fn list_page_and_search() {
        let mut item = thread();
        item["t"] = json!("thread");
        rt::<ListPage>(json!({"items":[item],"next":"1.2","asof":"77","total":1}));
        rt::<ListPage>(json!({"items":[],"next":null,"asof":"0","total":0}));
        rt::<SearchOut>(json!({"items":[item],"next":null,"did_you_mean":"mail","notice":"n"}));
    }

    #[test]
    fn sender_and_thread_doc() {
        rt::<SenderList>(
            json!({"senders":[{"addr":"a@b.example","name":"A","domain":"b.example",
            "n":2,"subjects":["s"],"category":"finance","warn":"x",
            "tile":{"text":"A","ring":"lo"},"thread_ids":["1","2"]}]}),
        );
        let mut item = thread();
        item["t"] = json!("thread");
        rt::<ThreadDoc>(json!({"thread":item,
            "messages":[{"id":"9","from":who(),"to":["a@b.example"],"cc":[],"at":5,"read":false,
                "text":"t","has_html":true,"show_html":false,"blocked_images":true,
                "trackers":["t.example"],
                "attachments":[{"n":0,"name":"a.pdf","type":"application/pdf","size":10}]}],
            "reply":{"from":"me@x.example","to":["a@b.example"],"cc":[],"subject":"Re: Hi"},
            "unsub":false}));
        rt::<Att>(json!({"n":1,"name":"b","type":"text/plain"}));
    }

    #[test]
    fn moved() {
        let m = rt::<Moved>(json!({"from":"needs-answer","to":"done"}));
        assert_eq!(m.from, crate::db::Container::NeedsAnswer);
        rt::<Option<Moved>>(Value::Null);
    }

    #[test]
    fn identities() {
        rt::<IdentityList>(json!({"identities":[{"addr":"me@x.example","name":"Me",
            "via":"Gmail","default":true,"signature":"-- me"},
            {"addr":"b@x.example","name":"B","via":"Resend","default":false}]}));
    }

    #[test]
    fn ops() {
        for v in [
            json!({"op":"done","ids":["1"]}),
            json!({"op":"trash","ids":["1"]}),
            json!({"op":"untrash","ids":["1"]}),
            json!({"op":"read","ids":["1"]}),
            json!({"op":"unread","ids":["1"]}),
            json!({"op":"unsnooze","ids":["1"]}),
            json!({"op":"move","ids":["1"],"to":"feed","always":false}),
            json!({"op":"move","ids":["1"],"to":"feed"}),
            json!({"op":"snooze","ids":["1"],"until":5}),
            json!({"op":"todo","ids":["1"],"on":true,"prev":"needs-answer"}),
            json!({"op":"aside","ids":["1"],"on":false}),
            json!({"op":"screen","addr":"a@b.example","decision":"allow","target":"feed"}),
            json!({"op":"screen","addr":"a@b.example","decision":"block"}),
            json!({"op":"stack_done","key":"github","from":"feed"}),
            json!({"op":"stack_trash","key":"github","from":"feed"}),
        ] {
            rt::<Op>(v);
        }
        assert!(serde_json::from_value::<Op>(json!({"op":"nope","ids":[]})).is_err());
    }

    #[test]
    fn actions_send_error() {
        rt::<OpResult>(json!({"ok":true,"undo":[{"op":"move","ids":["1"],"to":"done"}]}));
        rt::<OpResult>(json!({"ok":false,"error":"not found"}));
        rt::<ActionsIn>(json!({"ops":[{"op":"done","ids":["1"]}]}));
        rt::<ActionsOut>(json!({"results":[{"ok":true}],"counts":{},"open":1,"needs_you":0}));
        rt::<SendIn>(
            json!({"from":"me@x.example","to":["a@b.example"],"cc":[],"bcc":[],
            "subject":"s","body":"b","thread":"7","mode":"reply_all","quote":"below",
            "uploads":["u1"],"draft_key":"7","tzo":-60}),
        );
        rt::<SendIn>(
            json!({"from":"me@x.example","to":["a@b.example"],"subject":"s","body":"b",
            "mode":"new","quote":"none","tzo":0}),
        );
        rt::<SendOut>(json!({"outbox_id":"5","undo_until":1700000010,"moved_to":"done"}));
        rt::<ErrorBody>(json!({"error":{"code":"too_late","message":"sent"}}));
    }
}

#[cfg(test)]
mod tests_ops2 {
    use super::*;
    use serde_json::{Value, json};

    fn rt(v: Value) {
        let t: Op = serde_json::from_value(v.clone()).expect("parse");
        assert_eq!(serde_json::to_value(&t).expect("ser"), v);
    }

    #[test]
    fn op2_round_trips() {
        for v in [
            json!({"op":"mute","ids":["1"],"on":true}),
            json!({"op":"needs","ids":["1","2"],"on":false}),
            json!({"op":"remind","ids":["1"],"at":1700000000}),
            json!({"op":"remind","ids":["1"],"at":0}),
            json!({"op":"label","ids":["1"],"add":["Receipts"],"remove":[]}),
            json!({"op":"project","ids":["1"],"add":[],"remove":["Acme"]}),
            json!({"op":"delete_after","ids":["1"],"days":30}),
            json!({"op":"delete_after","ids":["1"],"days":0,"restore":"2027-01-13"}),
            json!({"op":"spam","ids":["1"]}),
            json!({"op":"not_spam","ids":["1"]}),
            json!({"op":"stack_move","key":"github:a/b","from":"feed","to":"paper-trail"}),
            json!({"op":"stack_move","key":"k","from":"feed","to":"done","always":false}),
        ] {
            rt(v);
        }
        assert!(serde_json::from_value::<Op>(json!({"op":"label","ids":["1"],"add":[]})).is_err());
    }
}

#[cfg(test)]
mod tests_views2 {
    use super::*;
    use serde::de::DeserializeOwned;
    use serde_json::{Value, json};

    fn rt<T: DeserializeOwned + Serialize>(v: Value) -> T {
        let t: T = serde_json::from_value(v.clone()).expect("parse");
        assert_eq!(serde_json::to_value(&t).expect("ser"), v);
        t
    }

    #[test]
    fn state_and_thread_v2_fields() {
        let s = rt::<State>(json!({"todo":false,"aside":false,"muted":false,
            "remind_at":1700000000,"delete_on":"2026-12-24"}));
        assert_eq!(s.delete_on.as_deref(), Some("2026-12-24"));
        let t = rt::<Thread>(
            json!({"id":"1","subject":"s","snippet":"","at":1,"unread":false,
            "n":1,"container":"done","from":{"name":"A","addr":"a@b.example","mine":false},
            "att":false,"needs":false,"labels":[],
            "state":{"todo":false,"aside":false,"muted":false},"projects":["Acme"]}),
        );
        assert_eq!(t.projects, ["Acme"]);
    }

    #[test]
    fn invite_and_doc() {
        rt::<Invite>(json!({"title":"Planning","start":1,"end":2,"all_day":false,
            "where":"Room 1","answer":"yes","cancelled":false,"can_answer":true}));
        rt::<Invite>(json!({"title":"Off","start":1,"end":2,"all_day":true,
            "cancelled":true,"can_answer":false}));
    }

    #[test]
    fn agenda_and_rsvp() {
        rt::<Agenda>(
            json!({"connected":true,"items":[{"id":"a1","start":1,"end":2,
            "all_day":false,"title":"Standup","where":"Cafe","answer":"maybe"},
            {"id":"b","start":0,"end":86400,"all_day":true,"title":"Trip"}]}),
        );
        rt::<Agenda>(json!({"connected":false,"items":[]}));
        rt::<RsvpIn>(json!({"answer":"no"}));
        rt::<RsvpOut>(json!({"answer":"yes","via":"calendar",
            "moved":{"from":"needs-answer","to":"done"}}));
        rt::<RsvpOut>(json!({"answer":"maybe","via":"mail","moved":null}));
    }
}

#[cfg(test)]
mod tests_send2 {
    use super::*;
    use serde::de::DeserializeOwned;
    use serde_json::{Value, json};

    fn rt<T: DeserializeOwned + Serialize>(v: Value) -> T {
        let t: T = serde_json::from_value(v.clone()).expect("parse");
        assert_eq!(serde_json::to_value(&t).expect("ser"), v);
        t
    }

    #[test]
    fn send_fields() {
        let i = rt::<SendIn>(
            json!({"from":"me@x.example","to":["a@b.example"],"subject":"s",
            "body":"b","thread":"7","mode":"forward","quote":"below","tzo":0,
            "send_at":1700003600,"after":"done","project":"Acme","resend_of":"9"}),
        );
        assert_eq!(i.send_at, Some(1_700_003_600));
        assert_eq!(i.after.as_deref(), Some("done"));
        let o =
            rt::<SendOut>(json!({"outbox_id":"5","undo_until":1700003600,"send_at":1700003600}));
        assert_eq!(o.send_at, Some(1_700_003_600));
    }

    #[test]
    fn config() {
        rt::<Config>(
            json!({"kaihuman_url":"https://app.kaihuman.com","calendar":true,
            "notify_scope":"all","categories":[{"id":"finance","label":"Finance"}],
            "delete_after_days":[14,30,182,365],
            "labels":[{"name":"Work","hue":12,"n":3,"unread":1}]}),
        );
        rt::<Config>(
            json!({"calendar":false,"notify_scope":"important","categories":[],
            "delete_after_days":[],"labels":[]}),
        );
    }
}

#[cfg(test)]
mod tagged_tests {
    use super::*;

    const T: &str = r#"{"t":"thread","id":"316","subject":"s","snippet":"x","at":1,"unread":true,"n":1,"container":"needs-answer","from":{"name":"D","addr":"a@x.example","mine":false},"att":false,"needs":false,"labels":[],"state":{"todo":false,"aside":false,"muted":false}}"#;

    /// A bare thread (stack `newest`, search items, thread doc) carries `t: "thread"` like a
    /// list item, so the app's `item.t === 'thread'` checks hold everywhere.
    #[test]
    fn bare_threads_are_tagged() {
        let t: Thread = serde_json::from_str(T).unwrap();
        let st = Stack {
            key: "k".into(),
            title: "k".into(),
            kind: "dev".into(),
            n: 2,
            unread: 0,
            at: 1,
            newest: t.clone(),
        };
        let v = serde_json::to_value(&st).unwrap();
        assert_eq!(v["newest"]["t"], "thread");
        let s = SearchOut {
            items: vec![t.clone()],
            next: None,
            did_you_mean: None,
            notice: None,
        };
        assert_eq!(serde_json::to_value(&s).unwrap()["items"][0]["t"], "thread");
        // Item keeps exactly one `t`, and a tagged thread reads back.
        let item = serde_json::to_string(&Item::Thread(t.clone())).unwrap();
        assert_eq!(item.matches("\"t\"").count(), 1);
        let back: Thread = serde_json::from_value(v["newest"].clone()).unwrap();
        assert_eq!(back, t);
    }
}

/// `GET /api/v1/widget`: compact snapshot for iOS widgets.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Widget {
    pub v: i64,
    pub at: i64,
    pub open: i64,
    pub needs_you: i64,
    pub needs_answer: Count,
    pub screener: WidgetScreener,
    pub waiting: WidgetTotal,
    pub todos: WidgetTotal,
    pub zero: Zero,
    pub agenda: Vec<AgendaItem>,
    pub top: Vec<WidgetTop>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WidgetScreener {
    pub senders: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WidgetTotal {
    pub total: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WidgetTop {
    pub id: Id,
    pub from: String,
    pub subject: String,
    pub at: i64,
    pub unread: bool,
}

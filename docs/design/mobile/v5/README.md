# Mobile v5 screenshots (web export, mock demo)

390x844 at deviceScaleFactor 2, light + dark (`-dark`). Made by `node mobile/e2e/shots-v5.mjs <base>/m/` against a fresh `DEMO_MOCK=1 DEMO_MOBILE_DIST=mobile/dist DEMO_SEND_FAILED=1 DEMO_SYNC_PROBLEM=1 <demo>` (read-only, changes nothing).

- `a-drawer.png`: left drawer menu open from Mail: account header, view tiles with counts, Organize / Review cards.
- `b-drawer-slide.png`: the drawer about half way through its slide in (~110 ms of 260 ms).
- `c-drawer-foot.png`: drawer scrolled: Review (Sent, Outbox & drafts, Activity, Calendar), Clean up, Settings card.
- `d-settings.png`: Settings with its big title.
- `e-projects.png`: Projects with its big title.
- `f-labels.png`: Labels with its big title.
- `g-rules.png`: Rules (Smart / Senders) with its big title.
- `h-outbox.png`: Outbox: failed, scheduled, sent but not filed.
- `i-sent.png`: Sent list: rows name the recipients ("To: …"), first recipient's tile.
- `j-mail.png`: Mail, Needs answer: GitHub stack with the logo, ref and status chip, category chips, bank logo.
- `k-feed-dev.png`: Feed: npm stack (logo, version ref, "Published" chip).
- `l-feed-dev-more.png`: Feed scrolled: GitHub CI row with a "Failed" chip, category chips.
- `m-stack.png`: the acme/api GitHub stack opened: "GitHub · acme/api", refs (#482, commit sha), status and label chips.
- `n-thread.png`: a GitHub thread: header with the brand logo, sender address.
- `o-mail-crates.png`: Needs answer further down: crates.io rows (Rust mark, version ref, "Published").

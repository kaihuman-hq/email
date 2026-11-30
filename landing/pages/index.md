+++
title = "email"
+++

```cv
page-header "email"
```

A calm, self-hosted client that uses Gmail as the mail store and spam filter, and your own domain for sending.

## Gmail underneath

Connects over IMAP with an app password. Every container is a Gmail label, so your organization stays visible in Gmail even when this client is offline. No OAuth tokens to expire.

## Send from your domain

Replies go out through Cloudflare Email Service, Resend or AWS SES, then land in Gmail's Sent folder so threads stay intact. Sends wait ten seconds, so you can undo.

## Containers, not an inbox pile

`screener` `needs-answer` `waiting` `feed` `paper-trail` `done`

Opinionated, keyboard-first, with tracking pixels stripped.

## kaihuman integration

Press one key to promote an email into **kaihuman**, where it becomes structured, actionable context.

---

Single Rust binary. Self-hosted. Yours.

# v17: attachments (compose + download): plan

Closes the gap in `docs/plans/v15-features.md` (rows "Attachments in compose", "Attachment download").

## Shared pieces

- `ImapCommand::FetchRaw { gm_msgid, ack: oneshot::Sender<Result<Vec<u8>, String>> }`: the sync
  worker looks up the stored `imap_uid`, runs `client::uid_fetch_capped` with
  `(X-GM-MSGID BODY.PEEK[])` on All Mail, checks the returned `gm_msgid`, and acks the raw bytes.
  An oversized message (> `MAX_MESSAGE_BYTES`, 25 MB) comes back as a stub: the ack is
  `Err("too large")`. Offline: `Err(IMAP_OFFLINE)` (not queued). Helper
  `web::attachments::fetch_raw(state, gm_msgid)` with a 60 s timeout.
  Why the whole message and not `BODY.PEEK[<section>]`: IMAP section numbers would have to be
  mapped onto mail_parser's part tree; one capped fetch + parse is simpler and has the same caps.
- `imap::parse::attachments(raw) -> Vec<(AttachmentMeta, Vec<u8>)>`: the downloadable
  attachments, i.e. `msg.attachments()` filtered by `!inline && !filename.is_empty()` (the same
  filter as `message_attachments` at ingest), in order. Index `n` in this list = download index.
- Migration 020: `message_attachments` gains `idx INTEGER`, `content_type TEXT`, `size INTEGER`
  (filled at ingest; older rows keep NULL, listed in rowid order, size shown as unknown).

## Download (WP-1)

- `GET /messages/{gm_msgid}/attachments/{n}` (auth like every route): fetch raw via `FetchRaw`,
  parse, pick `n`. Response: `Content-Disposition: attachment; filename="<ascii fallback>";
  filename*=UTF-8''<pct-encoded>` from a sanitized name (no path separators, control chars,
  quotes; max 150 chars; empty -> `attachment`), `X-Content-Type-Options: nosniff`,
  `Cache-Control: private, no-store`, `Content-Security-Policy: sandbox; default-src 'none'`.
  Content type: stored type if on a safe list (images except SVG, PDF, `text/plain`, audio, video,
  zip, office), else `application/octet-stream`. HTML / SVG / XML / JS are never served with
  their own type. `?inline=1` only for raster images and PDF (disposition `inline`), else ignored.
- `GET /messages/{gm_msgid}/attachments.zip`: optional "download all" -> skipped unless cheap
  (no zip crate in tree: skipped).
- Thread view: under each message with attachments, `ul.attachments` of
  `a.att[download]` chips: type icon (by extension/type: image, pdf, archive, sheet, doc, file),
  name, size; images/PDF also get a "Preview" link opening `?inline=1` in a new tab.
- Mock: `server/examples/demo` keeps raw MIME for a few demo messages with attachments and answers
  `FetchRaw` from that map.

## Compose (WP-2)

- Table `outbox_attachments` (migration 021): `id TEXT PK, outbox_id TEXT NULL, pos INTEGER,
  filename, content_type, size, data BLOB, created_at`. `outbox_id IS NULL` = uploaded, not yet
  sent. Uploads older than 2 days with no outbox row are purged on each upload.
- `POST /uploads?name=<filename>` body = raw bytes, `Content-Type` = file type
  (per-route `DefaultBodyLimit` = 40 MB hard cap) -> `{id, name, size, type}`.
  `DELETE /uploads/{id}` removes a pending one.
- `POST /send` gains `atts` (comma-separated upload ids) and `fwd_drop` (comma-separated original
  attachment indices the user removed; forward only). Total size over the identity provider's
  limit -> 413 with "Attachments are X MB; <provider> accepts up to Y MB". Limits
  (`ProviderConfig::max_attachment_bytes`, raw bytes): Gmail 25 MB, Cloudflare 25 MB,
  Resend 28 MB, SES 28 MB (both 40 MB after base64).
- On enqueue, uploads get `outbox_id`; forward fetches the original via `FetchRaw` and stores its
  attachments as rows of the outbox. Undo (`DELETE /outbox/{id}`) sets them back to pending, so a
  restored compose can send again.
- Worker: `process` / `retry_unarchived` load the rows into `email.attachments` before send /
  APPEND. Rows are deleted when the outbox row becomes `sent` (needed for the APPEND until then).
  Provider success is still recorded first; nothing re-sends.
- Browser: `islands/attachments.ts` (+ pure `attach-core.ts` with tests): button "Attach"
  (paperclip, `Ctrl/⌘ Shift A`), drag-and-drop on the form, paste of files; list with type icon,
  name, size, remove; running total vs the From identity's limit (`data-att-limit` on each From
  option), refused before upload when over the limit.

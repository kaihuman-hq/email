-- Projects (docs/plans/projects-plan.md): a project is the Gmail label `Projects/<name>`.
-- `project_pending`: the project chosen at compose, applied when the sent copy is ingested.
CREATE TABLE project_pending (
  message_id TEXT PRIMARY KEY,   -- Message-ID header of the outgoing mail, with <>
  outbox_id  TEXT NOT NULL,
  label      TEXT NOT NULL,      -- full label, "Projects/Acme"
  created_at INTEGER NOT NULL
);
CREATE INDEX idx_project_pending_outbox ON project_pending(outbox_id);
-- Local only, optional per project.
CREATE TABLE project_meta (
  label      TEXT PRIMARY KEY,
  hue        INTEGER,            -- chip / sidebar dot; NULL = derived from the name
  created_at INTEGER NOT NULL
);

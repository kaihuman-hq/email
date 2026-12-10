// Deploy skew check (pure, tested in build-core.test.ts): the shell carries the build id of the
// app.css / app.js it linked (`meta[name=app-build]`), every server answer the build it runs
// (`X-App-Build`). A tab opened before a deploy keeps old styles and code while fragments are new
// (the Projects timeline rendered unstyled that way), so a mismatch asks for a reload.

/** True when both ids are known and differ. */
export const stale = (mine: string | null | undefined, theirs: string | null | undefined): boolean =>
  !!mine && !!theirs && mine !== theirs;

/** Reload on its own only while nobody looks and no composer is open (drafts are saved anyway). */
export const autoReload = (hidden: boolean, composing: boolean): boolean => hidden && !composing;

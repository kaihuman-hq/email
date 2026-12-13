// Thin, feature-detected wrappers over Chrome's built-in (Gemini Nano) APIs. Everything runs on
// device; nothing here talks to a server. Each function resolves to undefined when unsupported.
type Avail = 'unavailable' | 'downloadable' | 'downloading' | 'available';
type Monitor = { addEventListener(t: 'downloadprogress', f: (e: { loaded: number }) => void): void };
interface Factory<O, S> {
  availability(o?: O): Promise<Avail>;
  create(o?: O & { monitor?: (m: Monitor) => void; signal?: AbortSignal }): Promise<S>;
}
interface Summ { summarize(t: string, o?: { context?: string }): Promise<string> }
interface Rewr { rewrite(t: string, o?: { context?: string }): Promise<string> }
interface LM {
  prompt(t: string, o?: { responseConstraint?: unknown; omitResponseConstraintInput?: boolean; signal?: AbortSignal }): Promise<string>;
  clone?(): Promise<LM>;
  destroy?(): void;
}
type LMOpts = { initialPrompts?: { role: string; content: string }[]; expectedInputs?: unknown[]; expectedOutputs?: unknown[]; temperature?: number; topK?: number };
const g = globalThis as unknown as {
  Summarizer?: Factory<Record<string, unknown>, Summ>;
  Rewriter?: Factory<Record<string, unknown>, Rewr>;
  LanguageModel?: Factory<LMOpts, LM>;
};

export type Kind = 'summarizer' | 'rewriter' | 'prompt';
const factory = (k: Kind) => (k === 'summarizer' ? g.Summarizer : k === 'rewriter' ? g.Rewriter : g.LanguageModel);
export type Progress = (pct: number | null) => void; // null = model ready / not downloading

const LANG = { expectedInputLanguages: ['en'], outputLanguage: 'en', expectedContextLanguages: ['en'] };
const PROMPT_IO = { expectedInputs: [{ type: 'text', languages: ['en'] }], expectedOutputs: [{ type: 'text', languages: ['en'] }] };

/** Whether the browser has the API and can (or could, after a download) run it. Never throws. */
export async function supported(k: Kind): Promise<boolean> {
  try {
    const f = factory(k) as Factory<Record<string, unknown>, unknown> | undefined;
    if (!f) return false;
    const a = await f.availability(k === 'prompt' ? PROMPT_IO : LANG);
    return a !== 'unavailable';
  } catch { return false; }
}

const cache = new Map<string, Promise<unknown>>();
function session<S>(key: string, make: (mon: (m: Monitor) => void) => Promise<S>, onProgress?: Progress): Promise<S> {
  const mon = (m: Monitor) => m.addEventListener('downloadprogress', (e) => onProgress?.(e.loaded >= 1 ? null : e.loaded));
  let p = cache.get(key) as Promise<S> | undefined;
  if (!p) {
    p = make(mon);
    cache.set(key, p);
    p.catch(() => cache.delete(key)); // retry next time
  }
  return p.finally(() => onProgress?.(null));
}

/** One-sentence-to-few-bullets TL;DR of `text`. */
export async function summarize(text: string, onProgress?: Progress): Promise<string> {
  const s = await session('sum', (monitor) => g.Summarizer!.create({ type: 'tldr', format: 'plain-text', length: 'short', sharedContext: 'An email conversation.', ...LANG, monitor }), onProgress);
  return (await s.summarize(text)).trim();
}

export type Tone = 'as-is' | 'more-formal' | 'more-casual';
export type Len = 'as-is' | 'shorter' | 'longer';
/** Rewrite an email draft with a tone/length change. */
export async function rewrite(text: string, tone: Tone, length: Len, onProgress?: Progress): Promise<string> {
  const r = await session(`rw:${tone}:${length}`, (monitor) => g.Rewriter!.create({ tone, length, format: 'plain-text', sharedContext: 'A draft email written by the sender.', ...LANG, monitor }), onProgress);
  return (await r.rewrite(text)).trim();
}

/** Prompt API call with JSON-schema constrained output; returns the parsed object. */
export async function promptJson<T>(system: string, user: string, schema: unknown, onProgress?: Progress, opts?: { omitSchema?: boolean }): Promise<T> {
  const o = { initialPrompts: [{ role: 'system', content: system }], temperature: 0.4, topK: 20, ...PROMPT_IO } as LMOpts;
  const base = await session(`lm:${system}`, (monitor) => g.LanguageModel!.create({ ...o, monitor } as LMOpts & { monitor: (m: Monitor) => void }), onProgress);
  // One throw-away clone per request: the cached base session never accumulates history.
  const lm = base.clone ? await base.clone() : await g.LanguageModel!.create(o);
  try {
    return JSON.parse(await lm.prompt(user, { responseConstraint: schema, omitResponseConstraintInput: !!opts?.omitSchema })) as T;
  } finally { lm.destroy?.(); }
}

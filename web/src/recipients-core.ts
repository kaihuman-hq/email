// Pure helpers of the recipient chip skin (compose plan 2.5): the comma list in the input stays
// the truth; chips are painted from `parseList` and `×` writes `removeAt` back.

export interface Recipient { name: string; addr: string; raw: string }

/** Entries of a To / Cc / Bcc value: split on `,` / `;` outside quotes and `<…>`. */
export function parseList(value: string): Recipient[] {
  const parts: string[] = [];
  let cur = '';
  let quote = false;
  let angle = false;
  for (const ch of value) {
    if (ch === '"' && !angle) quote = !quote;
    else if (ch === '<' && !quote) angle = true;
    else if (ch === '>' && !quote) angle = false;
    if ((ch === ',' || ch === ';') && !quote && !angle) { parts.push(cur); cur = ''; continue; }
    cur += ch;
  }
  parts.push(cur);
  const out: Recipient[] = [];
  for (const p of parts) {
    const raw = p.trim();
    if (!raw) continue;
    const m = /^(.*?)<([^<>]*)>\s*$/.exec(raw);
    if (m) out.push({ name: m[1].trim().replace(/^"(.*)"$/, '$1').trim(), addr: m[2].trim(), raw });
    else out.push({ name: '', addr: raw, raw });
  }
  return out;
}

/** The value without entry `i` (others kept as typed, joined with ", "). */
export function removeAt(value: string, i: number): string {
  const list = parseList(value);
  if (i < 0 || i >= list.length) return value;
  return list.filter((_, j) => j !== i).map((r) => r.raw).join(', ');
}

/** Avatar hue of an address, same as the server (`templates.rs::hue`). */
export function hue(s: string): number {
  let h = 7;
  for (const b of new TextEncoder().encode(s)) h = (Math.imul(h, 31) + b) >>> 0;
  return h % 360;
}

/** First letter or digit, upper case (`templates.rs::initial`). */
export function initial(name: string): string {
  const c = [...name].find((ch) => /[\p{L}\p{N}]/u.test(ch));
  return c ? c.toUpperCase() : '?';
}

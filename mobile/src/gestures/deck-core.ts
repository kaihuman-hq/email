// Pure helpers of the Screener card: a stable hue per address, the card's tint, the mail preview.

/** Hue 0..359 from an address (FNV-1a), for senders whose tile has no hue. */
export function hueOf(addr: string): number {
  let h = 0x811c9dc5;
  for (let i = 0; i < addr.length; i++) {
    h ^= addr.charCodeAt(i);
    h = Math.imul(h, 0x01000193) >>> 0;
  }
  return h % 360;
}

/** Wash at the top of the card, fading into the paper; soft in light, deep and quiet in dark. */
export function tint(hue: number, dark: boolean): { wash: string; ink: string } {
  return dark
    ? { wash: `hsl(${hue}, 30%, 22%)`, ink: `hsl(${hue}, 40%, 76%)` }
    : { wash: `hsl(${hue}, 55%, 91%)`, ink: `hsl(${hue}, 34%, 32%)` };
}

/** Opacity of strip `i` of `n` in the faked vertical gradient (1 at the top, 0 at the bottom, eased). */
export function washStep(i: number, n: number): number {
  if (n <= 1) return 1;
  const t = i / (n - 1);
  return Math.round(Math.pow(1 - t, 1.6) * 1000) / 1000;
}

/** Card depth in the deck: scale and downward offset of a card `depth` places behind the top. */
export function depthPose(depth: number): { scale: number; lift: number } {
  const d = Math.max(0, Math.min(depth, 3));
  return { scale: 1 - 0.045 * d, lift: 11 * d };
}

/** Body preview: paragraphs without quotes / signature, at most `max` chars, blank lines kept single. */
export function preview(text: string, max = 280): string {
  const out: string[] = [];
  let len = 0;
  for (const raw of text.replace(/\r\n/g, '\n').split('\n')) {
    if (raw === '-- ' || raw.trim() === '--') break;
    const l = raw.trim();
    if (l.startsWith('>') || /^on .{4,200}wrote:?$/i.test(l)) continue;
    if (!l) { if (out.length && out[out.length - 1] !== '') out.push(''); continue; }
    out.push(l.replace(/\s+/g, ' '));
    len += l.length;
    if (len >= max) break;
  }
  while (out.length && out[out.length - 1] === '') out.pop();
  const s = out.join('\n');
  return s.length > max ? `${s.slice(0, max - 1).trimEnd()}…` : s;
}

/** F5: what "let in" (right swipe) does for a sender: its suggested destination, else Needs answer. */
export function allowTarget(suggest?: 'feed' | 'paper-trail' | 'done'): 'allow' | 'feed' | 'records' | 'done' {
  return suggest === 'feed' ? 'feed' : suggest === 'paper-trail' ? 'records' : suggest === 'done' ? 'done' : 'allow';
}

/** Right-edge hint on a Screener card. */
export function allowHint(suggest?: 'feed' | 'paper-trail' | 'done'): string {
  return { allow: 'Let in', feed: 'Feed', records: 'Records', done: 'Done' }[allowTarget(suggest)] + '  →';
}

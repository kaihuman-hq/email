// Search excerpts carry <mark>…</mark> inside HTML-escaped text: split into plain and marked parts.
export interface Part { text: string; mark: boolean }

const unescape = (s: string) =>
  s.replace(/&lt;/g, '<').replace(/&gt;/g, '>').replace(/&quot;/g, '"').replace(/&#39;/g, "'").replace(/&amp;/g, '&');

export function parseMarks(html: string): Part[] {
  const out: Part[] = [];
  let mark = false;
  for (const tok of html.split(/(<\/?[a-zA-Z][^>]*>)/)) {
    const m = /^<(\/?)([a-zA-Z][a-zA-Z0-9]*)[^>]*>$/.exec(tok);
    if (m) {
      if (m[2]!.toLowerCase() === 'mark') mark = m[1] !== '/';
      continue;
    }
    const text = unescape(tok);
    if (!text) continue;
    const last = out[out.length - 1];
    if (last && last.mark === mark) last.text += text;
    else out.push({ text, mark });
  }
  return out;
}

// Collect conversation text from the open thread DOM (sandboxed iframes expose only `srcdoc`).
const strip = (html: string): string => {
  const d = new DOMParser().parseFromString(html, 'text/html');
  d.querySelectorAll('style,script,head').forEach((n) => n.remove());
  return (d.body.textContent ?? '').replace(/\s+/g, ' ').trim();
};

export interface Msg { who: string; text: string }

export function threadMessages(art: Element): Msg[] {
  return [...art.querySelectorAll('.message')].map((m) => {
    const frame = m.querySelector('iframe');
    const text = frame ? strip(frame.getAttribute('srcdoc') ?? '') : (m.querySelector('.body-text')?.textContent ?? '').replace(/\s+/g, ' ').trim();
    return { who: m.querySelector('.who strong')?.textContent ?? 'Unknown', text };
  });
}

/** Newest-biased transcript capped to `max` chars (small on-device models have small contexts). */
export function transcript(msgs: Msg[], max = 6000, each = 1500): string {
  const parts: string[] = [];
  let used = 0;
  for (const m of [...msgs].reverse()) {
    const p = `${m.who}: ${m.text.slice(0, each)}`;
    if (used + p.length > max && parts.length) break;
    parts.unshift(p);
    used += p.length;
  }
  return parts.join('\n\n');
}

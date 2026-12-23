// Renders the `?` dialog body and the hint bar from the key table (keymap.ts).
import { HINTS, type Hint, KEYMAP, SHOWN, alternatives, displayKeys, remap, shown, type When } from './keymap';

const CONTEXT: Partial<Record<When, string>> = {
  reader: 'Thread', compose: 'Composer', screener: 'Screener', zen: 'Zen', search: 'Search', calendar: 'Calendar',
};

const esc = (s: string): string => s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;');
const kbd = (part: string): string => `<kbd>${esc(SHOWN[part] ?? part)}</kbd>`;
const chord = (parts: string[]): string => parts.map(kbd).join(' ');

/** Key cell: alternatives separated by " / ", a range stays "1…6". */
export function keysHtml(keys: string): string {
  return keys.split(' / ').map((alt) => {
    const m = /^(.)…(.)$/u.exec(alt);
    return m ? `${kbd(m[1]!)}…${kbd(m[2]!)}` : chord(alt.split(' '));
  }).join(' / ');
}

export function helpHtml(): string {
  const map = remap();
  const groups = new Map<string, string[]>();
  for (const e of KEYMAP) {
    if (e.group === 'Calendar') continue; // the server renders this column (help::CALENDAR_KEYS)
    const ctx = CONTEXT[e.when];
    const row = `<div><dt>${keysHtml(displayKeys(e, map, KEYMAP))}</dt><dd>${ctx ? `<span class="ctx">${ctx}</span> ` : ''}${esc(e.label)}</dd></div>`;
    (groups.get(e.group) ?? groups.set(e.group, []).get(e.group)!).push(row);
  }
  return [...groups].map(([g, rows]) => `<h3>${esc(g)}</h3><dl>${rows.join('')}</dl>`).join('');
}

/** One hint-bar item; `keys` already in display form (remap applied). */
export const keyHint = (keys: string, label: string): string => `<span>${alternatives(keys).map(chord).join('')} ${esc(label)}</span>`;
const hint = (h: Hint): string => keyHint(shown(h.keys), h.label);

/** Hints left and right of the spacer. */
export function hintsHtml(): [string, string] {
  const i = HINTS.indexOf('spacer');
  const side = (l: (Hint | 'spacer')[]) => l.filter((h): h is Hint => h !== 'spacer').map(hint).join('');
  return [side(HINTS.slice(0, i)), side(HINTS.slice(i + 1))];
}

export function initHelp(): void {
  const body = document.querySelector<HTMLElement>('#help [data-help-keys]');
  // The rows go straight into `.keys` (its CSS styles direct `h3` / `dl` children).
  if (body) body.outerHTML = helpHtml();
  // The static spacer stays: the mock badge is injected right after it (web/mock.rs).
  const spacer = document.querySelector('#hints .spacer');
  if (spacer) {
    const [left, right] = hintsHtml();
    spacer.insertAdjacentHTML('beforebegin', left);
    spacer.insertAdjacentHTML('afterend', right);
  }
}

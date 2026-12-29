import { undoLastSend } from './undo-live';
import { escStep } from '../reply-slot-core';

/** Open reply form under the thread (v22 WP-B); Esc closes it before the reader, draft kept. */
const inlineReply = () => document.querySelector<HTMLElement>('#reply-slot > #compose.inline');
import { GOTO, archive, armAdvance, closeReader, compose, disarmAdvance, goDev, goList, kaihuman, markStackRead, openCursor, pref, reply, toggleNeeds, trash, undo, waiting } from './actions';
import { clearPicks, cursor, extendPick, isHead, move, moveQuad, pickAll, pickRead, quads, rows, setCursor, stackOf, stepQuad, switchTab, toggleStack, togglePick } from '../list';
import { remindPicker, snoozePicker, toggleMute, togglePin, toggleTodo } from './state';
import { bulkAll, markRead, reportSpam } from './bulk-lazy';
import { loadVisibleImages } from '../images';
import { toggleHelp, togglePreview } from '../view';
import { enterZen, exitZen, peeking, toggleZen, togglePeek, zenOn } from '../zen';
import { answerCursor, toggleSet } from './rsvp-rows';
import { keyAnswer } from '../rsvp-core';
import { decide, inScreener } from '../screener';
import { toast } from '../toast';
import { openProjectPicker } from '../projects-entry';
import { KEYMAP, remap } from '../keymap';
import { translateKey } from '../keymap-core';

/** The event as if `key` had been pressed (everything else is the real event's). */
const withKey = (ev: KeyboardEvent, key: string): KeyboardEvent =>
  new Proxy(ev, {
    get(t, p) {
      if (p === 'key') return key;
      const v = Reflect.get(t, p, t) as unknown;
      return typeof v === 'function' ? (v as (...a: unknown[]) => unknown).bind(t) : v;
    },
  });

const typing = (t: EventTarget | null): boolean => {
  const el = t as HTMLElement | null;
  return !!el && (/^(INPUT|TEXTAREA|SELECT)$/.test(el.tagName) || el.isContentEditable);
};
const control = (t: EventTarget | null): boolean => !!(t as Element | null)?.closest?.('a[href], button, summary, [role=menuitem]');
const reading = () => !!document.getElementById('app')?.classList.contains('has-pane');
// The thread's Unsubscribe button: here, not in the compose-extra chunk (fix2), so it works before
// that chunk has loaded.
document.addEventListener('click', (e) => {
  const b = (e.target as Element).closest<HTMLElement>('[data-unsub]');
  if (b) void import('./compose-extra').then((m) => m.unsubscribe(b.dataset.unsub));
});
const palette = (mode?: string) => window.dispatchEvent(new CustomEvent('open-palette', { detail: { mode } }));

/** Reader keys whose action takes the open thread away: the next row opens instead (v20 auto-advance). */
const ADVANCE = new Set(['e', 'w', '#', 'Delete', 'h', 'm', 't']);

let bound = false;
let goto = 0; // `g` pressed: the next key picks a view
let star = 0; // `*` pressed: `a` selects all, `n` selects none

export function keys(): void {
  // One listener per page, however many mount points end up in the document.
  if (bound) return;
  bound = true;
  const step = (d: number) => {
    if (reading()) {
      if (!document.querySelector('#pane article[data-thrid]')) return;
      if (move(d, true)) openCursor();
    } else move(d);
  };
  const open = () => {
    const c = cursor();
    if (!c) return;
    if (isHead(c)) toggleStack(stackOf(c));
    else c.querySelector<HTMLElement>('.line')?.click();
  };
  const expand = (on: boolean) => {
    const c = cursor();
    const st = stackOf(c);
    if (!c || !st) return;
    if (!on && !isHead(c)) setCursor(st.querySelector<HTMLElement>('.stack-head'));
    toggleStack(st, on);
  };

  document.addEventListener('keydown', (ev) => {
    let e = ev;
    const mod = e.metaKey || e.ctrlKey;
    if (mod && e.key.toLowerCase() === 'k') {
      e.preventDefault();
      palette();
      return;
    }
    if (document.querySelector('dialog[open], .palette-backdrop:not([hidden])')) return;
    if (e.key === 'Escape') {
      disarmAdvance();
      if (typing(e.target)) (e.target as HTMLElement).blur();
      else if (clearPicks()) { /* picks cleared */ }
      else if (escStep(!!inlineReply(), reading()) === 'form') inlineReply()?.remove();
      else if (reading()) closeReader();
      // Zen: peek closes first, then zen itself.
      else if (zenOn()) { if (peeking()) togglePeek(); else exitZen(); }
      return;
    }
    if (typing(e.target) || e.altKey) return;
    // Key remap (fix WP-4, pref `keymap`): a remapped target acts as the original key; a freed
    // original does nothing. Not inside a chord (`g e`, `* a`), whose second key is a plain letter.
    if (!mod && ev.key.length === 1 && !(goto && Date.now() - goto < 1500) && !(star && Date.now() - star < 1500)) {
      const t = translateKey(ev.key, remap(), KEYMAP);
      if (t === 'dead') return;
      if (t !== ev.key) e = withKey(ev, t);
    }
    // A picker (h, m) closes the reader only when an item is chosen, so the arm waits for that;
    // any other key (or a click, `main.ts`) cancels it.
    const chord = (goto && Date.now() - goto < 1500) || (star && Date.now() - star < 1500);
    if (reading() && !mod && !chord && ADVANCE.has(e.key)) armAdvance();
    else if (e.key !== 'Shift') disarmAdvance();
    // Settings (WP-E) `pref:keys` = off: single-key shortcuts are off, Ctrl/⌘ ones stay.
    if (!mod && e.key.length === 1 && pref('keys') === 'off') return;
    if (mod) {
      if (e.key.toLowerCase() === 'a' && !reading()) { e.preventDefault(); pickAll(); }
      // Overview grid: Ctrl/⌘ + arrows move between the quadrants.
      else if (e.key.startsWith('Arrow') && !reading() && quads().length && moveQuad(e.key)) e.preventDefault();
      return;
    }
    if (goto && Date.now() - goto < 1500) {
      goto = 0;
      if (e.key === 'd') { e.preventDefault(); goDev(); return; }
      if (e.key === 'z') { e.preventDefault(); enterZen(true); return; }
      // Gmail / Superhuman: `g i` = inbox (Needs answer), `g l` = go to a label.
      if (e.key === 'i') { e.preventDefault(); goList(GOTO.a!); return; }
      if (e.key === 'l') { e.preventDefault(); palette('goto-label'); return; }
      if (e.key === 'x') { e.preventDefault(); goList('/view/proposed'); return; } // v16: To be deleted
      if (e.key === ',') { e.preventDefault(); location.assign('/security'); return; } // v19: full page
      const url = GOTO[e.key];
      if (url) { e.preventDefault(); goList(url); return; }
    }
    goto = 0;
    if (star && Date.now() - star < 1500) {
      star = 0;
      if (e.key === 'a' || e.key === 'n') {
        e.preventDefault();
        if (e.key === 'a') pickAll(); else clearPicks();
        return;
      }
      if (e.key === 'r' || e.key === 'u') { e.preventDefault(); pickRead(e.key === 'r'); return; }
    }
    // Shift+↓/↑ and Shift+J/K extend the selection from the cursor.
    if (!reading() && ((e.shiftKey && (e.key === 'ArrowDown' || e.key === 'ArrowUp')) || e.key === 'J' || e.key === 'K')) {
      e.preventDefault();
      extendPick(e.key === 'ArrowDown' || e.key === 'J' ? 1 : -1);
      return;
    }
    // Screener (v21 D1): `y` allow, `b` block; moves wait for a decision (`#` and `!` stay).
    if (inScreener()) {
      if (e.key === 'y' || e.key === 'b') { e.preventDefault(); decide(e.key === 'y' ? 'allow' : 'block'); return; }
      if (e.key === 'e' || e.key === 'w' || e.key === 'm') { e.preventDefault(); toast('Decide first: y allow · b block'); return; }
    }
    switch (e.key) {
      case 'g': goto = Date.now(); break;
      case '[': case ']':
        // Reader: Done and open the next (]) / previous ([) row. Overview list: switch quadrant.
        if (reading()) {
          if (!document.querySelector('#pane article[data-thrid]')) return;
          e.preventDefault();
          armAdvance(e.key === ']' ? 'next' : 'previous');
          // Already in Done: nothing moves, just step on.
          if (document.querySelector<HTMLElement>('#pane article[data-thrid]')?.dataset.container === 'done') closeReader();
          else archive();
        } else if (stepQuad(e.key === ']' ? 1 : -1)) e.preventDefault();
        break;
      // Overview: switch the Feed | Records tab.
      case '\\': if (!reading() && switchTab()) e.preventDefault(); break;
      // Overview: Tab / Shift+Tab also switch lists (fields keep their native Tab: `typing` returned above).
      case 'Tab': if (!reading() && quads().length && stepQuad(e.shiftKey ? -1 : 1)) e.preventDefault(); break;
      // Arrow keys scroll an open thread; j/k still step to the next one.
      case 'ArrowDown': case 'ArrowUp': if (reading()) return; // falls through
      case 'j': case 'k': e.preventDefault(); step(e.key === 'j' || e.key === 'ArrowDown' ? 1 : -1); break;
      case 'o':
      case 'Enter': {
        // Enter on a focused control (button, link) keeps its native action; focus left on a
        // row or the list by a click must not swallow it.
        if (e.key === 'Enter' && control(e.target)) return;
        if (reading()) return;
        e.preventDefault();
        open();
        break;
      }
      case 'Home': case 'End': {
        if (reading()) return;
        const r = rows();
        if (!r.length) return;
        e.preventDefault();
        setCursor(r[e.key === 'Home' ? 0 : r.length - 1]!);
        break;
      }
      case 'ArrowRight': if (!reading()) expand(true); break;
      case 'ArrowLeft': if (!reading()) expand(false); break;
      case 'u': disarmAdvance(); closeReader(); break;
      case 'e': archive(); break;
      case 'w': waiting(); break;
      case '#': case 'Delete': e.preventDefault(); trash(); break;
      case 'm': e.preventDefault(); palette('move'); break;
      case 'l': e.preventDefault(); palette('label'); break;
      case 'P': if (!e.shiftKey) return; e.preventDefault(); openProjectPicker(); break;
      case 'L': if (!e.shiftKey) return; e.preventDefault(); void import('./rule-from-mail').then((m) => m.ruleFromMail()); break;
      case 'n': toggleNeeds(); break;
      case 'h': e.preventDefault(); snoozePicker(); break;
      case 'H': if (!e.shiftKey) return; e.preventDefault(); remindPicker(); break;
      case 'M': if (!e.shiftKey) return; void toggleMute(); break;
      case 's': void togglePin(); break;
      case 't': void toggleTodo(); break;
      case 'I': if (!markStackRead()) markRead(true); break;
      case 'U': markRead(false); break;
      case '!': e.preventDefault(); reportSpam(); break;
      case '*': if (!reading()) { e.preventDefault(); star = Date.now(); } break;
      case 'z': if (!undoLastSend()) undo(); break;
      case 'r': reply(); break;
      case 'a': reply('all'); break;
      case 'F': if (!e.shiftKey) return; reply('forward'); break;
      case 'p': kaihuman(); break;
      case 'x': { const c = cursor(); if (c && !reading()) togglePick(c); break; }
      case 'i': loadVisibleImages(); break;
      case 'v': if (zenOn()) togglePeek(); else togglePreview(); break;
      case ' ': if (!zenOn() || reading() || control(e.target)) return; e.preventDefault(); togglePeek(); break;
      case 'Z': if (!e.shiftKey) return; toggleZen(); break;
      case 'c': compose(); break;
      case 'O': if (!e.shiftKey) return; void import('./compose-extra').then((m) => m.unsubscribe()); break;
      case 'D': if (!e.shiftKey || reading()) return; e.preventDefault(); void import('../proposals').then((m) => m.deleteAllProposed()); break;
      case 'y': if (reading()) return; void import('../proposals').then((m) => m.keepCursor()); break;
      // v18: answer the calendar invite of the cursor row.
      case 'Y': case 'T': case 'N': { const a = keyAnswer(e.key, e.shiftKey); if (!a || !answerCursor(a)) return; e.preventDefault(); break; }
      case 'C': if (!e.shiftKey || !toggleSet(cursor())) return; e.preventDefault(); break;
      case '?': toggleHelp(); break;
      case '.': e.preventDefault(); palette(); break; // Gmail: more actions
      case '/': e.preventDefault(); (document.getElementById('rules-q') ?? document.getElementById('q'))?.focus(); break;
      case '1': case '2': case '3': case '4': case '5': case '6':
        document.querySelectorAll<HTMLElement>('#sidebar .container-link')[Number(e.key) - 1]?.click();
        break;
      default: return;
    }
  });
}

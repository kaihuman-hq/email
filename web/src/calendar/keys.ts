// Capture-phase key listener for `#calendar` (pattern of `categories.ts`): calendar keys stop here,
// everything else (and `g` plus the key after it) falls through to `islands/keys.ts`.
import { keyAction, type Action } from './keys-core.ts';
import { KEYMAP, remap } from '../keymap';
import { translateKey } from '../keymap-core';

let gAt = 0;

const typing = (t: EventTarget | null): boolean => {
  const el = t as HTMLElement | null;
  return !!el && (/^(INPUT|TEXTAREA|SELECT)$/.test(el.tagName) || el.isContentEditable);
};

export function initCalendarKeys(handle: (a: Action, e: KeyboardEvent) => void): void {
  document.addEventListener('keydown', (e) => {
    const root = document.getElementById('calendar');
    if (!root || !root.isConnected) return;
    const mods = e.ctrlKey || e.metaKey || e.altKey;
    if (e.key === 'g' && !mods && !typing(e.target)) { gAt = Date.now(); return; }
    const gArmed = Date.now() - gAt < 1500;
    if (!['Shift', 'Control', 'Alt', 'Meta'].includes(e.key)) gAt = 0;
    // Key remap (pref `keymap`, calendar keys only): a target acts as the original key, a freed
    // original does nothing (and must not reach the mail keys either).
    let key = e.key;
    if (!mods && key.length === 1) {
      const t = translateKey(key, remap(), KEYMAP, 'calendar');
      if (t === 'dead') {
        if (!typing(e.target) && !document.querySelector('dialog[open]')) { e.preventDefault(); e.stopPropagation(); }
        return;
      }
      key = t;
    }
    const a = keyAction(
      { key, shift: e.shiftKey, ctrl: e.ctrlKey, meta: e.metaKey, alt: e.altKey },
      {
        typing: typing(e.target),
        dialog: !!document.querySelector('dialog[open]'),
        pane: !!document.getElementById('app')?.classList.contains('has-pane'),
        gArmed,
      },
    );
    if (!a) return;
    // Inside the popover, Enter and Tab work its buttons and links.
    if ((e.target as Element | null)?.closest?.('.cal-pop') && (a === 'open' || a === 'tab' || a === 'shift-tab')) return;
    e.preventDefault();
    e.stopPropagation();
    handle(a, e);
  }, true);
}

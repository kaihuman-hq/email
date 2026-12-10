// "Create rule from this email" entry (palette, Shift L): a chunk, the editor itself is `rule-editor`.
import htmx from 'htmx.org';
import { cursor } from '../list';
import { currentThread } from './actions';

/** The open thread, the cursor row, or a stack head's newest member. */
export function ruleThread(): string | null {
  const t = currentThread();
  if (t) return t.id;
  return cursor()?.closest('li.stack')?.querySelector<HTMLElement>('.stack-items [data-thrid]')?.dataset.thrid ?? null;
}
/** Open the smart-rule editor prefilled from that email (`GET /smart-rules?thread=`). */
export function ruleFromMail(): void {
  const id = ruleThread();
  if (id) void htmx.ajax('get', `/smart-rules?thread=${encodeURIComponent(id)}`, '#pane');
}

// Metro-only: bundles the manage fixtures and sets the seed of fixture-manage-core.ts at load.
import activity from '../../fixtures/activity.json';
import projects from '../../fixtures/projects.json';
import contacts from '../../fixtures/project-contacts.json';
import rules from '../../fixtures/rules.json';
import senderRules from '../../fixtures/sender-rules.json';
import outbox from '../../fixtures/outbox.json';
import signatures from '../../fixtures/signatures.json';
import { setManageSeed, type ManageSeed } from './fixture-manage-core.ts';
import type { Prefs } from './types';

// Demo prefs survive a reload on web (the demo's mail does not: it resets on restart).
const KEY = 'kmail.demo.prefs';
const store = (globalThis as { localStorage?: Storage }).localStorage;
function stored(): Prefs | undefined {
  try { const v = store?.getItem(KEY); return v ? (JSON.parse(v) as Prefs) : undefined; } catch { return undefined; }
}

setManageSeed({
  ...(JSON.parse(JSON.stringify({ activity, projects, contacts, rules, senderRules, outbox, signatures })) as ManageSeed),
  prefs: stored(),
  savePrefs: (p: Prefs) => { try { store?.setItem(KEY, JSON.stringify(p)); } catch { /* private mode */ } },
});

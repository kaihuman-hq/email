// Metro-only: bundles the manage fixtures and sets the seed of fixture-manage-core.ts at load.
import activity from '../../fixtures/activity.json';
import projects from '../../fixtures/projects.json';
import contacts from '../../fixtures/project-contacts.json';
import rules from '../../fixtures/rules.json';
import senderRules from '../../fixtures/sender-rules.json';
import outbox from '../../fixtures/outbox.json';
import signatures from '../../fixtures/signatures.json';
import { setManageSeed, type ManageSeed } from './fixture-manage-core.ts';

setManageSeed(JSON.parse(JSON.stringify({ activity, projects, contacts, rules, senderRules, outbox, signatures })) as ManageSeed);

// Temporary shim for the `ruleRequest` contract; the parallel rule.ts rewrite exports it. At merge,
// import `ruleRequest` from './rule' in ui.ts and delete this file.
import { rulePrompt, ruleSchema, RULE_SYSTEM, type RuleDraft } from './rule';

export function ruleRequest(text: string, labels: string[], prev?: RuleDraft): { system: string; prompt: string; schema: unknown } {
  const base = rulePrompt(text, labels);
  const prompt = prev ? `${base}\nCurrent rule (change it as described): ${JSON.stringify({ name: prev.name, match: prev.conditions.match, conditions: prev.conditions.conditions, actions: prev.actions })}` : base;
  return { system: RULE_SYSTEM, prompt, schema: ruleSchema(labels) };
}

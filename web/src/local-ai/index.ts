// Progressive enhancement with Chrome's on-device models. No-ops where the APIs are missing.
import { enhance } from './ui';

export function initLocalAI(): void {
  const g = globalThis as Record<string, unknown>;
  if (!('Summarizer' in g || 'LanguageModel' in g || 'Rewriter' in g)) return; // nothing to offer: add no UI
  document.body.addEventListener('htmx:afterSwap', () => enhance(document));
  enhance(document);
}

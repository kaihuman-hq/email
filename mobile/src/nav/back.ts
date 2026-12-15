// The one place that calls router.back() (back-lint-core.test.ts checks it).
import { router } from 'expo-router';
import { backTarget } from './back-core.ts';
import { lastTab } from './last-tab';

/** Close / Cancel: pop the screen, or replace it with `fallback` when nothing is below. */
export function goBack(fallback: string = lastTab()): void {
  const step = backTarget(router.canGoBack(), fallback);
  if (step.kind === 'back') router.back();
  else router.replace(step.href as never);
}

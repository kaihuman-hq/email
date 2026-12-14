// Shape checks for the triage fixtures (WP-M3 fills it): the checker for a fixture file name,
// or null to fall back to the built-in ones in check-core.ts.
export function triageChecker(_file: string): ((v: unknown) => string[]) | null {
  return null;
}

// Shape checks for the manage fixtures (WP-M4 fills it): the checker for a fixture file name,
// or null to fall back to the built-in ones in check-core.ts.
export function manageChecker(_file: string): ((v: unknown) => string[]) | null {
  return null;
}

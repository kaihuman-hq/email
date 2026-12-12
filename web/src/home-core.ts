// Home view (`/home`, server: web/home.rs): pure helpers for the chunk in home.ts.

/** Ranges of the two segmented controls and their stored defaults. */
export const CHOICES: Record<string, readonly string[]> = { 'home-ar': ['24h', '7d', '4w'], 'home-rep': ['y', 'w'] };

/** Stored choice for a control, or null when missing / not one of its values. */
export function storedChoice(name: string, raw: string | null): string | null {
  const ok = CHOICES[name];
  return ok && raw !== null && ok.includes(raw) ? raw : null;
}

/** Tooltip anchor: centered above the mark, kept `pad` px inside the window. */
export function tipPos(r: { left: number; top: number; width: number }, tipW: number, winW: number, pad = 8): { x: number; y: number } {
  const half = tipW / 2;
  const x = Math.min(Math.max(r.left + r.width / 2, pad + half), winW - pad - half);
  return { x, y: Math.max(r.top, 40) };
}

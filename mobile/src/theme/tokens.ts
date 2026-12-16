// Graphite / white palette after the iOS reference look: soft neutral greys, one blue accent.

export interface Palette {
  bg: string; pane: string; card: string; fg: string; fg2: string; mut: string;
  line: string; line2: string; acc: string; accSub: string; accText: string; onAcc: string;
  ok: string; bad: string; warn: string; warnBg: string;
  ringHi: string; ringMid: string; ringLo: string; scrim: string;
  /** Card edge: a hairline in light, a 1 px lighter edge in dark. */
  edge: string;
  /** Dock / pill surface (paper, slightly lifted). */
  dock: string;
  /** A sheet of paper under another (stack layers, pressed rows on cards). */
  paper2: string;
  /** Warm shadow colour for paper layers (used by `lift`). */
  shade: string;
  /** Unread mark (the one accent in a row): brand lime. */
  mark: string;
  /** Ring around the lime mark so it reads on light paper (transparent in dark). */
  markEdge: string;
}

export const light: Palette = {
  bg: '#f7f7f6', pane: '#f0f0ef', card: '#ffffff', fg: '#191919', fg2: '#3d3d3d', mut: '#8a8a88',
  line: '#ececea', line2: '#dcdcda', acc: '#2f6fd6', accSub: '#e9f0fc', accText: '#2459b3', onAcc: '#ffffff',
  ok: '#137d41', bad: '#c62a2a', warn: '#8d4400', warnBg: '#ffe8b6',
  ringHi: '#3d3d3d', ringMid: '#8a8a88', ringLo: '#d6d6d4', scrim: 'rgba(0,0,0,0.22)',
  edge: '#e6e6e4', dock: 'rgb(255,255,255)',
  paper2: '#efefed', shade: 'rgba(0,0,0,', mark: '#E6FF4A', markEdge: 'rgba(12,13,12,0.55)',
};

export const dark: Palette = {
  bg: '#191919', pane: '#1f1f1f', card: '#232323', fg: '#f4f4f4', fg2: '#cfcfcf', mut: '#8f8f8f',
  line: '#262626', line2: '#373737', acc: '#4f8ff0', accSub: '#1d2a40', accText: '#9cc0ff', onAcc: '#0a111f',
  ok: '#63ca84', bad: '#fd736d', warn: '#f2b966', warnBg: '#523709',
  ringHi: '#b0b0b0', ringMid: '#666666', ringLo: '#3a3a3a', scrim: 'rgba(0,0,0,0.55)',
  edge: '#2e2e2e', dock: 'rgb(44,44,44)',
  paper2: '#2a2a2a', shade: 'rgba(0,0,0,', mark: '#E6FF4A', markEdge: 'transparent',
};

/** kaihuman brand (the app icon): Lime on Ink. Only for unread marks and calls to action (new mail, Reply, Send). */
export const brand = { lime: '#E6FF4A', ink: '#0C0D0C' } as const;

/** Paper depth: a soft, warm drop shadow (level 1 = card, 2 = floating dock / button). */
export function lift(c: Palette, level: 1 | 2 = 1): { boxShadow: string } {
  const dark = c.bg === '#191919';
  const a = dark ? (level === 1 ? 0.35 : 0.55) : (level === 1 ? 0.07 : 0.12);
  const b = dark ? 0.4 : (level === 1 ? 0.05 : 0.06);
  return level === 1
    ? { boxShadow: `0px 1px 2px ${c.shade}${b}), 0px 6px 18px ${c.shade}${a})` }
    : { boxShadow: `0px 2px 6px ${c.shade}${b}), 0px 12px 32px ${c.shade}${a})` };
}

// One calm sans family (the iOS reference look): the old serif keys point at Inter, so every screen
// follows without a second family.
export const font = {
  serif: 'Inter_500Medium',
  serifItalic: 'Inter_400Regular',
  serifMedium: 'Inter_600SemiBold',
  serifLight: 'Inter_400Regular',
  sans: 'Inter_400Regular',
  sansMedium: 'Inter_500Medium',
  sansSemi: 'Inter_600SemiBold',
} as const;

export const space = { xs: 4, s: 8, m: 12, l: 16, xl: 24, xxl: 32 } as const;
export const radius = { card: 20, pill: 999, tile: 999, row: 0 } as const;
export const size = { row: 64, dock: 54, tile: 40, hit: 44 } as const;
/** Horizontal page margin: generous, like a printed page. */
export const gutter = 22;

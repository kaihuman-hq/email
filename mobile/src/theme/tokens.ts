// "Ink & paper": the web's tokens (web/src/app.css :root, dark) as sRGB hex for React Native.

export interface Palette {
  bg: string; pane: string; card: string; fg: string; fg2: string; mut: string;
  line: string; line2: string; acc: string; accSub: string; accText: string; onAcc: string;
  ok: string; bad: string; warn: string; warnBg: string;
  ringHi: string; ringMid: string; ringLo: string; scrim: string;
  /** Card edge: a hairline in light, a 1 px lighter edge in dark. */
  edge: string;
  /** Dock / pill surface (paper, slightly lifted). */
  dock: string;
}

export const light: Palette = {
  bg: '#fdfcfa', pane: '#fbfaf7', card: '#ffffff', fg: '#16181d', fg2: '#3b3d44', mut: '#6c6f76',
  line: '#ebe9e5', line2: '#d3d1cd', acc: '#3552bc', accSub: '#eef2fe', accText: '#2941a3', onAcc: '#ffffff',
  ok: '#137d41', bad: '#ba1d27', warn: '#8d4400', warnBg: '#ffe8b6',
  ringHi: '#3b3d44', ringMid: '#8a8c93', ringLo: '#d3d1cd', scrim: 'rgba(22,24,29,0.22)',
  edge: '#ebe9e5', dock: 'rgba(253,252,250,0.96)',
};

export const dark: Palette = {
  bg: '#0f1013', pane: '#121417', card: '#16171b', fg: '#edebe7', fg2: '#c6c4be', mut: '#8d8f95',
  line: '#222328', line2: '#313338', acc: '#7fa0fc', accSub: '#1c2338', accText: '#a8c2ff', onAcc: '#0a111f',
  ok: '#63ca84', bad: '#fd736d', warn: '#f2b966', warnBg: '#523709',
  ringHi: '#a9abb0', ringMid: '#63656b', ringLo: '#3a3c41', scrim: 'rgba(0,0,0,0.55)',
  edge: '#26272d', dock: 'rgba(24,25,29,0.96)',
};

export const font = {
  serif: 'Newsreader_400Regular',
  serifItalic: 'Newsreader_400Regular_Italic',
  serifMedium: 'Newsreader_500Medium',
  serifLight: 'Newsreader_300Light',
  sans: 'Inter_400Regular',
  sansMedium: 'Inter_500Medium',
  sansSemi: 'Inter_600SemiBold',
} as const;

export const space = { xs: 4, s: 8, m: 12, l: 16, xl: 24, xxl: 32 } as const;
export const radius = { card: 20, pill: 999, tile: 999, row: 0 } as const;
export const size = { row: 64, dock: 56, tile: 36, hit: 44 } as const;
/** Horizontal page margin: generous, like a printed page. */
export const gutter = 22;

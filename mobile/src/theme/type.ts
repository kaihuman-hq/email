// Type scale. Base sizes in pt; `scaled` multiplies them by the web stand-in for Dynamic Type
// (native Text already follows the OS font scale on its own).
import type { TextStyle } from 'react-native';
import { font } from './tokens';

const base = {
  display: { fontFamily: font.serif, fontSize: 46, lineHeight: 50, letterSpacing: -0.9 },
  /** Today's one sentence under the date. */
  lede: { fontFamily: font.serifItalic, fontSize: 20, lineHeight: 27, letterSpacing: -0.1 },
  /** Sender / stack title in rows: the serif voice of the list. */
  sender: { fontFamily: font.serif, fontSize: 18, lineHeight: 23, letterSpacing: -0.15 },
  subject: { fontFamily: font.sans, fontSize: 14.5, lineHeight: 20 },
  snippet: { fontFamily: font.sans, fontSize: 13.5, lineHeight: 19 },
  /** Row times: small, tabular so columns of times line up. */
  time: { fontFamily: font.sans, fontSize: 12.5, lineHeight: 16, fontVariant: ['tabular-nums'] },
  numeral: { fontFamily: font.serif, fontSize: 30, lineHeight: 34, letterSpacing: -0.4 },
  title: { fontFamily: font.serif, fontSize: 28, lineHeight: 34, letterSpacing: -0.3 },
  headline: { fontFamily: font.serif, fontSize: 21, lineHeight: 26, letterSpacing: -0.1 },
  serifBody: { fontFamily: font.serifItalic, fontSize: 18, lineHeight: 25 },
  body: { fontFamily: font.sans, fontSize: 16, lineHeight: 25 },
  row1: { fontFamily: font.sans, fontSize: 15, lineHeight: 20 },
  row2: { fontFamily: font.sans, fontSize: 14, lineHeight: 19 },
  ui: { fontFamily: font.sansMedium, fontSize: 15, lineHeight: 20 },
  meta: { fontFamily: font.sans, fontSize: 13, lineHeight: 18 },
  small: { fontFamily: font.sans, fontSize: 12, lineHeight: 16 },
  eyebrow: { fontFamily: font.sansMedium, fontSize: 11, lineHeight: 14, letterSpacing: 1.4, textTransform: 'uppercase' },
} satisfies Record<string, TextStyle>;

export type TypeName = keyof typeof base;
export type TypeScale = Record<TypeName, TextStyle>;

export function scaled(k: number): TypeScale {
  const out = {} as TypeScale;
  for (const [name, s] of Object.entries(base) as [TypeName, TextStyle][]) {
    out[name] = {
      ...s,
      fontSize: (s.fontSize ?? 14) * k,
      lineHeight: s.lineHeight ? Math.round(s.lineHeight * k) : undefined,
      letterSpacing: s.letterSpacing,
    };
  }
  return out;
}

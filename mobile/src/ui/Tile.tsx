// Sender tile: initials (or the brand's short text) on a soft hue, with the activity ring.
import { View } from 'react-native';
import type { Tile as TileData } from '../api/types';
import { useTheme } from '../theme';
import { T } from './T';

function tint(hue: number | undefined, dark: boolean): { bg: string; fg: string } {
  if (hue === undefined) return dark ? { bg: '#24262b', fg: '#c6c4be' } : { bg: '#efede9', fg: '#3b3d44' };
  return dark
    ? { bg: `hsl(${hue}, 18%, 20%)`, fg: `hsl(${hue}, 38%, 78%)` }
    : { bg: `hsl(${hue}, 38%, 93%)`, fg: `hsl(${hue}, 32%, 32%)` };
}

export function Tile({ tile, size = 38 }: { tile?: TileData; size?: number }) {
  const { c, scheme } = useTheme();
  const data = tile ?? { text: '?', ring: 'lo' as const };
  const dark = scheme === 'dark';
  const brand = !!data.svc;
  const col = brand ? { bg: c.fg, fg: c.bg } : tint(data.hue, dark);
  const ring = { hi: c.ringHi, mid: c.ringMid, lo: c.ringLo, me: c.acc }[data.ring];
  const inner = size - 6;
  const text = data.text.slice(0, 2);
  return (
    <View style={{ width: size, height: size, borderRadius: size, borderWidth: 1, borderColor: ring,
      alignItems: 'center', justifyContent: 'center' }}>
      <View style={{ width: inner, height: inner, borderRadius: inner, backgroundColor: col.bg,
        alignItems: 'center', justifyContent: 'center' }}>
        <T allowFontScaling={false} style={{ color: col.fg, fontSize: inner * (text.length > 1 ? 0.36 : 0.42),
          lineHeight: inner * 0.5, letterSpacing: 0.3, fontFamily: brand ? 'Inter_600SemiBold' : 'Inter_500Medium' }}>
          {text}
        </T>
      </View>
    </View>
  );
}

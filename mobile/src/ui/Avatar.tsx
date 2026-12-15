// The one sender avatar. Brands (by address, or the server's tile.svc) are brand-coloured rounded
// squares with their Simple Icons mark (assets/logos), or their monogram ("TR") when there is none; people are circles with serif initials on a hue tint
// from the address, inside a thin activity ring (hi / mid; "me" = accent).
import { memo } from 'react';
import { Image, View } from 'react-native';
import type { Tile as TileData } from '../api/types';
import { font, useTheme } from '../theme';
import { LOGOS } from './logos';
import { brandFor, hueOf, initials } from './services-core';
import { T } from './T';

function tint(hue: number | undefined, dark: boolean): { bg: string; fg: string } {
  if (hue === undefined) return dark ? { bg: '#24262b', fg: '#c6c4be' } : { bg: '#ece8e0', fg: '#3b3d44' };
  return dark
    ? { bg: `hsl(${hue}, 20%, 21%)`, fg: `hsl(${hue}, 48%, 80%)` }
    : { bg: `hsl(${hue}, 44%, 90%)`, fg: `hsl(${hue}, 36%, 30%)` };
}

/** Very dark brand tiles need an edge on dark paper. */
const isDarkHex = (hex: string) => {
  const h = hex.replace('#', '');
  const f = h.length === 3 ? h.split('').map((x) => x + x).join('') : h;
  const n = parseInt(f, 16);
  const l = 0.299 * ((n >> 16) & 255) + 0.587 * ((n >> 8) & 255) + 0.114 * (n & 255);
  return l < 60;
};

export interface AvatarProps {
  tile?: TileData;
  addr?: string;
  name?: string;
  size?: number;
  /** Draw the activity ring (default true). */
  ring?: boolean;
}

export const Avatar = memo(function Avatar({ tile, addr = '', name = '', size = 40, ring = true }: AvatarProps) {
  const { c, scheme } = useTheme();
  const dark = scheme === 'dark';
  const brand = brandFor(addr, tile?.svc);
  if (brand) {
    const g = brand.glyph;
    const k = g.length >= 3 ? 0.3 : g.length === 2 ? 0.38 : 0.46;
    const logo = brand.slug ? LOGOS[brand.slug] : undefined;
    return (
      <View accessibilityElementsHidden importantForAccessibility="no-hide-descendants" testID={logo ? `logo-${brand.slug}` : undefined}
        style={{ width: size, height: size, borderRadius: size * 0.3, backgroundColor: brand.bg,
          alignItems: 'center', justifyContent: 'center',
          borderWidth: dark && isDarkHex(brand.bg) ? 1 : 0, borderColor: c.line2 }}>
        {logo ? <Image source={logo} resizeMode="contain" style={{ width: size * 0.54, height: size * 0.54 }} /> : <T allowFontScaling={false} style={{ color: brand.fg, fontFamily: font.sansSemi, fontSize: size * k,
          lineHeight: size * k * 1.2, letterSpacing: g.length > 1 ? -0.4 : 0 }}>{g}</T>}
      </View>
    );
  }
  const hue = tile?.hue ?? (addr ? hueOf(addr) : undefined);
  const col = tint(hue, dark);
  const text = name || addr ? initials(name, addr) : (tile?.text ?? '?').slice(0, 2);
  const r = tile?.ring;
  const ringColor = !ring ? undefined : r === 'me' ? c.acc : r === 'hi' ? c.ringMid : r === 'mid' ? c.line2 : undefined;
  const inner = ringColor ? size - 6 : size;
  const k = text.length > 1 ? 0.4 : 0.5;
  const disc = (
    <View style={{ width: inner, height: inner, borderRadius: inner, backgroundColor: col.bg,
      alignItems: 'center', justifyContent: 'center' }}>
      <T allowFontScaling={false} style={{ color: col.fg, fontFamily: font.serifMedium, fontSize: inner * k,
        lineHeight: inner * k * 1.15, letterSpacing: text.length > 1 ? 0.2 : 0 }}>{text}</T>
    </View>
  );
  return (
    <View accessibilityElementsHidden importantForAccessibility="no-hide-descendants"
      style={{ width: size, height: size, borderRadius: size, alignItems: 'center', justifyContent: 'center',
        borderWidth: ringColor ? 1 : 0, borderColor: ringColor }}>
      {disc}
    </View>
  );
});

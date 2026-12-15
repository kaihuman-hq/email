// Small line glyphs drawn with Views (no icon library): check, clock, close. Crisp at any scale:
// borders and bars only, 2 pt strokes, colour from the caller.
import { StyleSheet, View } from 'react-native';

interface GlyphProps { color: string; size?: number; stroke?: number }

/** A check: the classic rotated corner (two borders of a tall box). */
export function Check({ color, size = 22, stroke = 2.5 }: GlyphProps) {
  return (
    <View style={{ width: size, height: size, alignItems: 'center', justifyContent: 'center' }}>
      <View
        style={{
          width: size * 0.34, height: size * 0.62, marginTop: -size * 0.12,
          borderRightWidth: stroke, borderBottomWidth: stroke, borderColor: color,
          transform: [{ rotate: '45deg' }],
        }}
      />
    </View>
  );
}

/** A clock: a ring with two hands (12 and 3 o'clock, i.e. "later"). */
export function Clock({ color, size = 22, stroke = 2 }: GlyphProps) {
  const r = size / 2;
  return (
    <View style={{ width: size, height: size, borderRadius: r, borderWidth: stroke, borderColor: color }}>
      <View style={[s.hand, { backgroundColor: color, width: stroke, height: r * 0.55, left: r - stroke * 1.5, top: r * 0.45 - stroke }]} />
      <View style={[s.hand, { backgroundColor: color, height: stroke, width: r * 0.45, left: r - stroke * 1.5, top: r - stroke * 1.5 }]} />
    </View>
  );
}

/** A trash can: lid with a handle, tapered body drawn as a box with side borders. */
export function Trash({ color, size = 22, stroke = 2 }: GlyphProps) {
  return (
    <View style={{ width: size, height: size, alignItems: 'center' }}>
      <View style={{ position: 'absolute', top: size * 0.08, width: size * 0.3, height: size * 0.12, borderTopLeftRadius: 2, borderTopRightRadius: 2, borderWidth: stroke * 0.8, borderBottomWidth: 0, borderColor: color }} />
      <View style={{ position: 'absolute', top: size * 0.2, width: size * 0.86, height: stroke, backgroundColor: color, borderRadius: stroke }} />
      <View style={{ position: 'absolute', top: size * 0.28, width: size * 0.62, height: size * 0.64, borderWidth: stroke, borderTopWidth: 0, borderBottomLeftRadius: 3, borderBottomRightRadius: 3, borderColor: color }} />
    </View>
  );
}

/** A close cross: two bars at ±45 deg. */
export function Close({ color, size = 18, stroke = 2 }: GlyphProps) {
  const bar = { position: 'absolute' as const, width: size * 1.2, height: stroke, backgroundColor: color, borderRadius: stroke };
  return (
    <View style={{ width: size, height: size, alignItems: 'center', justifyContent: 'center' }}>
      <View style={[bar, { transform: [{ rotate: '45deg' }] }]} />
      <View style={[bar, { transform: [{ rotate: '-45deg' }] }]} />
    </View>
  );
}

const s = StyleSheet.create({ hand: { position: 'absolute', borderRadius: 2 } });

// Small glyphs drawn with plain views (no icon font, no svg): hairline strokes only.
import { View, type ViewStyle } from 'react-native';

export type IconName = 'clip' | 'check' | 'clock' | 'plus' | 'chevron' | 'more' | 'back' | 'reply' | 'close' | 'gear' | 'trash'
  | 'mail' | 'today' | 'search' | 'person' | 'lines' | 'receipt' | 'checkbox' | 'flag' | 'moon'
  | 'menu' | 'up' | 'sun' | 'folder';

export function Icon({ name, color, size = 14, stroke = 1.5 }: { name: IconName; color: string; size?: number; stroke?: number }) {
  const box: ViewStyle = { width: size, height: size, alignItems: 'center', justifyContent: 'center' };
  switch (name) {
    case 'clip':
      return (
        <View style={box}>
          <View style={{ width: size * 0.38, height: size * 0.86, borderRadius: size, borderWidth: stroke * 0.9,
            borderColor: color, transform: [{ rotate: '40deg' }] }} />
        </View>
      );
    case 'check':
      return (
        <View style={box}>
          <View style={{ width: size * 0.34, height: size * 0.62, borderRightWidth: stroke, borderBottomWidth: stroke,
            borderColor: color, transform: [{ translateY: -size * 0.08 }, { rotate: '45deg' }] }} />
        </View>
      );
    case 'clock':
      return (
        <View style={box}>
          <View style={{ width: size * 0.9, height: size * 0.9, borderRadius: size, borderWidth: stroke, borderColor: color }} />
          <View style={{ position: 'absolute', width: stroke, height: size * 0.3, backgroundColor: color, top: size * 0.22, left: size / 2 - stroke / 2 }} />
          <View style={{ position: 'absolute', height: stroke, width: size * 0.22, backgroundColor: color, top: size / 2 - stroke / 2, left: size / 2 }} />
        </View>
      );
    case 'plus':
    case 'close':
      return (
        <View style={[box, name === 'close' && { transform: [{ rotate: '45deg' }] }]}>
          <View style={{ position: 'absolute', width: size * 0.8, height: stroke, backgroundColor: color, borderRadius: stroke }} />
          <View style={{ position: 'absolute', height: size * 0.8, width: stroke, backgroundColor: color, borderRadius: stroke }} />
        </View>
      );
    case 'chevron':
      return (
        <View style={box}>
          <View style={{ width: size * 0.42, height: size * 0.42, borderRightWidth: stroke, borderBottomWidth: stroke,
            borderColor: color, transform: [{ translateY: -size * 0.12 }, { rotate: '45deg' }] }} />
        </View>
      );
    case 'back':
      return (
        <View style={box}>
          <View style={{ width: size * 0.5, height: size * 0.5, borderLeftWidth: stroke, borderBottomWidth: stroke,
            borderColor: color, transform: [{ translateX: size * 0.1 }, { rotate: '45deg' }] }} />
        </View>
      );
    case 'more':
      return (
        <View style={[box, { flexDirection: 'row', gap: size * 0.14 }]}>
          {[0, 1, 2].map((i) => (
            <View key={i} style={{ width: size * 0.16, height: size * 0.16, borderRadius: size, backgroundColor: color }} />
          ))}
        </View>
      );
    case 'trash':
      return (
        <View style={box}>
          <View style={{ position: 'absolute', top: size * 0.08, width: size * 0.3, height: size * 0.12, borderTopLeftRadius: 1, borderTopRightRadius: 1, borderWidth: stroke, borderBottomWidth: 0, borderColor: color }} />
          <View style={{ position: 'absolute', top: size * 0.2, width: size * 0.8, height: stroke, backgroundColor: color, borderRadius: stroke }} />
          <View style={{ position: 'absolute', top: size * 0.28, width: size * 0.56, height: size * 0.62, borderWidth: stroke, borderTopWidth: 0, borderBottomLeftRadius: 2, borderBottomRightRadius: 2, borderColor: color }} />
        </View>
      );
    case 'gear': {
      // ring + eight teeth
      const r = size * 0.4;
      const tooth = size * 0.17;
      return (
        <View style={box}>
          {Array.from({ length: 8 }, (_, i) => {
            const a = (i * Math.PI) / 4;
            return (
              <View key={i} style={{ position: 'absolute', width: tooth, height: tooth, borderRadius: stroke * 0.6, backgroundColor: color,
                left: size / 2 + Math.cos(a) * r - tooth / 2, top: size / 2 + Math.sin(a) * r - tooth / 2 }} />
            );
          })}
          <View style={{ width: size * 0.66, height: size * 0.66, borderRadius: size, borderWidth: stroke * 1.3, borderColor: color }} />
          <View style={{ position: 'absolute', width: size * 0.22, height: size * 0.22, borderRadius: size, borderWidth: stroke, borderColor: color }} />
        </View>
      );
    }
    case 'reply':
      return (
        <View style={box}>
          <View style={{ width: size * 0.62, height: size * 0.5, borderTopWidth: stroke, borderRightWidth: stroke,
            borderTopRightRadius: size * 0.4, borderColor: color, transform: [{ translateX: size * 0.08 }] }} />
          <View style={{ position: 'absolute', left: size * 0.12, top: size * 0.12, width: size * 0.3, height: size * 0.3,
            borderLeftWidth: stroke, borderBottomWidth: stroke, borderColor: color, transform: [{ rotate: '45deg' }] }} />
        </View>
      );
    case 'mail':
      // envelope: box + the flap's V
      return (
        <View style={box}>
          <View style={{ width: size * 0.9, height: size * 0.66, borderRadius: size * 0.08, borderWidth: stroke, borderColor: color, overflow: 'hidden', alignItems: 'center' }}>
            <View style={{ width: size * 0.56, height: size * 0.56, borderRightWidth: stroke, borderBottomWidth: stroke, borderColor: color,
              transform: [{ translateY: -size * 0.34 }, { rotate: '45deg' }] }} />
          </View>
        </View>
      );
    case 'today':
      // calendar leaf: box, a heavier top edge, one day dot
      return (
        <View style={box}>
          <View style={{ width: size * 0.84, height: size * 0.8, borderRadius: size * 0.1, borderWidth: stroke, borderTopWidth: stroke * 2.4, borderColor: color,
            alignItems: 'center', justifyContent: 'center' }}>
            <View style={{ width: size * 0.18, height: size * 0.18, borderRadius: size, backgroundColor: color, marginTop: size * 0.04 }} />
          </View>
          <View style={{ position: 'absolute', top: size * 0.02, left: size * 0.3, width: stroke, height: size * 0.16, backgroundColor: color }} />
          <View style={{ position: 'absolute', top: size * 0.02, right: size * 0.3, width: stroke, height: size * 0.16, backgroundColor: color }} />
        </View>
      );
    case 'search':
      return (
        <View style={box}>
          <View style={{ position: 'absolute', left: size * 0.08, top: size * 0.08, width: size * 0.62, height: size * 0.62, borderRadius: size, borderWidth: stroke, borderColor: color }} />
          <View style={{ position: 'absolute', left: size * 0.62, top: size * 0.6, width: size * 0.34, height: stroke * 1.2, borderRadius: stroke, backgroundColor: color,
            transform: [{ rotate: '45deg' }] }} />
        </View>
      );
    case 'person':
      return (
        <View style={box}>
          <View style={{ position: 'absolute', top: size * 0.06, width: size * 0.4, height: size * 0.4, borderRadius: size, borderWidth: stroke, borderColor: color }} />
          <View style={{ position: 'absolute', bottom: size * 0.04, width: size * 0.8, height: size * 0.4, borderTopLeftRadius: size, borderTopRightRadius: size,
            borderWidth: stroke, borderBottomWidth: 0, borderColor: color }} />
        </View>
      );
    case 'lines':
      return (
        <View style={[box, { gap: size * 0.18 }]}>
          {[0.86, 0.86, 0.56].map((w, i) => (
            <View key={i} style={{ alignSelf: 'flex-start', marginLeft: size * 0.07, width: size * w, height: stroke, borderRadius: stroke, backgroundColor: color }} />
          ))}
        </View>
      );
    case 'receipt':
      return (
        <View style={box}>
          <View style={{ width: size * 0.68, height: size * 0.9, borderRadius: size * 0.06, borderWidth: stroke, borderColor: color, paddingTop: size * 0.2, paddingLeft: size * 0.12, gap: size * 0.14 }}>
            <View style={{ width: size * 0.36, height: stroke, backgroundColor: color }} />
            <View style={{ width: size * 0.24, height: stroke, backgroundColor: color }} />
          </View>
        </View>
      );
    case 'checkbox':
      return (
        <View style={box}>
          <View style={{ width: size * 0.82, height: size * 0.82, borderRadius: size * 0.16, borderWidth: stroke, borderColor: color, alignItems: 'center', justifyContent: 'center' }}>
            <View style={{ width: size * 0.2, height: size * 0.38, borderRightWidth: stroke, borderBottomWidth: stroke, borderColor: color,
              transform: [{ translateY: -size * 0.04 }, { rotate: '45deg' }] }} />
          </View>
        </View>
      );
    case 'flag':
      return (
        <View style={box}>
          <View style={{ position: 'absolute', left: size * 0.18, top: size * 0.06, width: stroke, height: size * 0.88, backgroundColor: color }} />
          <View style={{ position: 'absolute', left: size * 0.18, top: size * 0.08, width: size * 0.62, height: size * 0.42, borderWidth: stroke, borderLeftWidth: 0,
            borderTopRightRadius: size * 0.06, borderBottomRightRadius: size * 0.06, borderColor: color }} />
        </View>
      );
    case 'menu':
      // two strokes, the lower one shorter (the reference's menu glyph)
      return (
        <View style={[box, { gap: size * 0.26 }]}>
          <View style={{ width: size * 0.86, height: stroke, borderRadius: stroke, backgroundColor: color }} />
          <View style={{ width: size * 0.5, height: stroke, borderRadius: stroke, backgroundColor: color }} />
        </View>
      );
    case 'up':
      // arrow up: a stem and a chevron head
      return (
        <View style={box}>
          <View style={{ position: 'absolute', top: size * 0.12, width: stroke, height: size * 0.78, borderRadius: stroke, backgroundColor: color }} />
          <View style={{ position: 'absolute', top: size * 0.14, width: size * 0.5, height: size * 0.5, borderLeftWidth: stroke, borderTopWidth: stroke,
            borderColor: color, transform: [{ rotate: '45deg' }] }} />
        </View>
      );
    case 'sun':
      // a small ring with eight short rays
      return (
        <View style={box}>
          <View style={{ width: size * 0.42, height: size * 0.42, borderRadius: size, borderWidth: stroke, borderColor: color }} />
          {[0, 45, 90, 135].map((r) => (
            <View key={r} style={{ position: 'absolute', width: stroke, height: size, transform: [{ rotate: `${r}deg` }], justifyContent: 'space-between' }}>
              <View style={{ height: size * 0.16, backgroundColor: color, borderRadius: stroke }} />
              <View style={{ height: size * 0.16, backgroundColor: color, borderRadius: stroke }} />
            </View>
          ))}
        </View>
      );
    case 'folder':
      // folder: a tab on the top left of a rounded box
      return (
        <View style={box}>
          <View style={{ position: 'absolute', top: size * 0.12, left: size * 0.06, width: size * 0.4, height: size * 0.2, borderTopLeftRadius: size * 0.08,
            borderTopRightRadius: size * 0.08, borderWidth: stroke, borderBottomWidth: 0, borderColor: color }} />
          <View style={{ position: 'absolute', top: size * 0.28, left: size * 0.06, width: size * 0.88, height: size * 0.6, borderRadius: size * 0.1,
            borderWidth: stroke, borderColor: color }} />
        </View>
      );
    case 'moon':
      // crescent: a ring drawn on one side only
      return (
        <View style={box}>
          <View style={{ width: size * 0.8, height: size * 0.8, borderRadius: size, borderLeftWidth: stroke * 2.2, borderBottomWidth: stroke * 1.2,
            borderColor: color, transform: [{ rotate: '20deg' }] }} />
        </View>
      );
  }
}

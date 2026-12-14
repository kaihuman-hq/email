// Small glyphs drawn with plain views (no icon font, no svg): hairline strokes only.
import { View, type ViewStyle } from 'react-native';

export type IconName = 'clip' | 'check' | 'clock' | 'plus' | 'chevron' | 'more' | 'back' | 'reply' | 'close' | 'gear' | 'trash';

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
  }
}

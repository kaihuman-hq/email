// A thin progress ring without SVG: two clipped halves, each holding a half ring that rotates into
// view (right half covers 0..50 %, left half 50..100 %). `value` is a shared 0..1, so callers can
// animate it (zero's one stroke, the sent pill draining) or set it plainly (Clear's share).
import { StyleSheet, View } from 'react-native';
import Animated, { useAnimatedStyle, type SharedValue } from 'react-native-reanimated';

interface RingProps {
  value: SharedValue<number>;
  size: number;
  stroke?: number;
  color: string;
  /** Track colour under the stroke (also hides the seam at 0 / 50 %). */
  track?: string;
}

export function Ring({ value, size, stroke = 2, color, track }: RingProps) {
  const half = size / 2;
  const circle = { width: size, height: size, borderRadius: half, borderWidth: stroke, borderColor: color };

  // Right clip shows angles 0..180: the LEFT half ring turns clockwise into it.
  const right = useAnimatedStyle(() => {
    const p = Math.max(0, Math.min(1, value.value));
    return { transform: [{ rotate: `${Math.min(p, 0.5) * 360}deg` }], opacity: p > 0 ? 1 : 0 };
  });
  // Left clip shows 180..360: the RIGHT half ring turns into it once past half.
  const left = useAnimatedStyle(() => {
    const p = Math.max(0, Math.min(1, value.value));
    return { transform: [{ rotate: `${Math.max(0, p - 0.5) * 360}deg` }], opacity: p > 0.5 ? 1 : 0 };
  });

  return (
    <View style={{ width: size, height: size }} pointerEvents="none">
      {track ? <View style={[StyleSheet.absoluteFill, circle, { borderColor: track }]} /> : null}
      {/* right clip */}
      <View style={[s.clip, { left: half, width: half, height: size }]}>
        <Animated.View style={[{ position: 'absolute', left: -half, width: size, height: size }, right]}>
          <View style={[s.clip, { left: 0, width: half, height: size }]}>
            <View style={circle} />
          </View>
        </Animated.View>
      </View>
      {/* left clip */}
      <View style={[s.clip, { left: 0, width: half, height: size }]}>
        <Animated.View style={[{ position: 'absolute', left: 0, width: size, height: size }, left]}>
          <View style={[s.clip, { left: half, width: half, height: size }]}>
            <View style={[circle, { marginLeft: -half }]} />
          </View>
        </Animated.View>
      </View>
    </View>
  );
}

const s = StyleSheet.create({ clip: { position: 'absolute', top: 0, overflow: 'hidden' } });

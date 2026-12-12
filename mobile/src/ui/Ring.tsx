// A thin progress ring drawn with two clipped half arcs (no svg). Animates once with a spring.
import { useEffect } from 'react';
import { View } from 'react-native';
import Animated, { useAnimatedStyle, useSharedValue, withTiming, Easing } from 'react-native-reanimated';

export function Ring({ size, stroke = 2, progress, color, track, children }: {
  size: number; stroke?: number; progress: number; color: string; track: string; children?: React.ReactNode;
}) {
  const p = useSharedValue(0);
  useEffect(() => {
    p.value = withTiming(Math.max(0, Math.min(1, progress)), { duration: 700, easing: Easing.out(Easing.cubic) });
  }, [progress, p]);
  const half = size / 2;
  const arc = {
    position: 'absolute' as const, width: size, height: size, borderRadius: half, borderWidth: stroke,
    borderColor: 'transparent', borderTopColor: color, borderRightColor: color,
  };
  // The arc covers 0..180 deg after a 45 deg turn; rotating it by (360p - 180) and clipping to one half
  // shows exactly the share p.
  const right = useAnimatedStyle(() => {
    const deg = p.value <= 0.5 ? 360 * p.value - 180 : 0;
    return { transform: [{ rotate: `${45 + deg}deg` }], opacity: p.value > 0.001 ? 1 : 0 };
  });
  const left = useAnimatedStyle(() => ({
    transform: [{ rotate: `${45 + 360 * p.value - 180}deg` }], opacity: p.value > 0.5 ? 1 : 0,
  }));
  return (
    <View style={{ width: size, height: size, alignItems: 'center', justifyContent: 'center' }}>
      <View style={{ position: 'absolute', width: size, height: size, borderRadius: half, borderWidth: stroke, borderColor: track }} />
      <View style={{ position: 'absolute', left: half, top: 0, width: half, height: size, overflow: 'hidden' }}>
        <Animated.View style={[arc, { left: -half }, right]} />
      </View>
      <View style={{ position: 'absolute', left: 0, top: 0, width: half, height: size, overflow: 'hidden' }}>
        <Animated.View style={[arc, { left: 0 }, left]} />
      </View>
      {children}
    </View>
  );
}

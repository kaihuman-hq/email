// The one floating dock: Today · Mail · Search in a pill, and a separate round compose button.
// iOS 26: GlassView when the API is there, else a blurred paper pill; web: plain paper pill.
// Hides while scrolling down (useDockHider), comes back on scroll up.
import { Platform, Pressable, StyleSheet, View, type ViewStyle } from 'react-native';
import Animated, {
  useAnimatedScrollHandler, useAnimatedStyle, useSharedValue, withSpring, withTiming, type SharedValue,
} from 'react-native-reanimated';
import { useSafeAreaInsets } from 'react-native-safe-area-context';
import { router } from 'expo-router';
import { BlurView } from 'expo-blur';
import { GlassView, isGlassEffectAPIAvailable } from 'expo-glass-effect';
import { spring, useTheme } from '../theme';
import { Icon } from './Icon';
import { T } from './T';

export type DockTab = 'today' | 'mail' | 'search';

export function useDockHider() {
  const hidden = useSharedValue(0);
  const last = useSharedValue(0);
  const onScroll = useAnimatedScrollHandler((e) => {
    const y = e.contentOffset.y;
    const dy = y - last.value;
    if (y < 32) hidden.value = 0;
    else if (dy > 6) hidden.value = 1;
    else if (dy < -6) hidden.value = 0;
    last.value = y;
  });
  return { hidden, onScroll };
}

/** Space a scroll view leaves at its end so the last row clears the dock. */
export function useDockSpace() {
  const insets = useSafeAreaInsets();
  return insets.bottom + 96;
}

const glass = Platform.OS === 'ios' && isGlassEffectAPIAvailable();

function Surface({ style, children }: { style: ViewStyle; children: React.ReactNode }) {
  const { c, scheme } = useTheme();
  const edge = { borderWidth: StyleSheet.hairlineWidth * 2, borderColor: scheme === 'dark' ? c.line2 : c.line2 };
  if (glass) return <GlassView glassEffectStyle="regular" style={[style, { overflow: 'hidden' }]}>{children}</GlassView>;
  if (Platform.OS === 'ios') {
    return (
      <BlurView intensity={60} tint={scheme === 'dark' ? 'dark' : 'light'} style={[style, edge, { overflow: 'hidden' }]}>
        {children}
      </BlurView>
    );
  }
  return <View style={[style, edge, { backgroundColor: c.dock }]}>{children}</View>;
}

const TABS: { key: DockTab; label: string; href: string }[] = [
  { key: 'today', label: 'Today', href: '/today' },
  { key: 'mail', label: 'Mail', href: '/list' },
  { key: 'search', label: 'Search', href: '/search' },
];

export function Dock({ active, hidden, demo }: { active: DockTab; hidden?: SharedValue<number>; demo?: boolean }) {
  const { c, reduceMotion, fontScale } = useTheme();
  const insets = useSafeAreaInsets();
  const anim = useAnimatedStyle(() => {
    const h = hidden ? hidden.value : 0;
    if (reduceMotion) return { opacity: withTiming(h ? 0 : 1, { duration: 160 }) };
    return { transform: [{ translateY: withSpring(h ? 140 : 0, spring) }], opacity: withTiming(h ? 0 : 1, { duration: 220 }) };
  });
  const k = Math.min(Math.max(fontScale, 1), 1.2);
  const h = 54 * k;
  const padX = fontScale > 1.1 ? 11 : 15;
  return (
    <Animated.View pointerEvents="box-none"
      style={[{ position: 'absolute', left: 0, right: 0, bottom: insets.bottom + 12, alignItems: 'center' }, anim]}>
      <View style={{ flexDirection: 'row', alignItems: 'center', gap: 10 }}>
        <Surface style={{ height: h, borderRadius: h, flexDirection: 'row', alignItems: 'center', paddingHorizontal: 6 }}>
          {demo ? (
            <View style={{ marginLeft: 8, marginRight: 2, paddingHorizontal: 8, paddingVertical: 3, borderRadius: 99, backgroundColor: c.accSub }}>
              <T v="eyebrow" c="accText" allowFontScaling={false} style={{ fontSize: 9.5, lineHeight: 12, letterSpacing: 1.2 }}>Demo</T>
            </View>
          ) : null}
          {TABS.map((tab) => {
            const on = tab.key === active;
            return (
              <Pressable key={tab.key} accessibilityRole="tab" accessibilityState={{ selected: on }}
                onPress={() => { if (!on) router.replace(tab.href as never); }}
                style={({ pressed }) => ({ height: h, paddingHorizontal: padX, alignItems: 'center', justifyContent: 'center', opacity: pressed ? 0.6 : 1 })}>
                <T v="ui" c={on ? 'fg' : 'mut'} weight={on ? 'semi' : 'medium'} allowFontScaling={false} style={{ fontSize: 14 * k, lineHeight: 18 * k }}>{tab.label}</T>
                <View style={{ position: 'absolute', bottom: h * 0.16, width: 4, height: 4, borderRadius: 4, backgroundColor: on ? c.acc : 'transparent' }} />
              </Pressable>
            );
          })}
        </Surface>
        <Pressable accessibilityRole="button" accessibilityLabel="New mail" onPress={() => router.push('/compose' as never)}
          style={({ pressed }) => ({ width: h, height: h, borderRadius: h, backgroundColor: c.acc, alignItems: 'center',
            justifyContent: 'center', opacity: pressed ? 0.8 : 1, transform: [{ scale: pressed ? 0.96 : 1 }] })}>
          <Icon name="plus" color={c.onAcc} size={18} stroke={1.8} />
        </Pressable>
      </View>
    </Animated.View>
  );
}

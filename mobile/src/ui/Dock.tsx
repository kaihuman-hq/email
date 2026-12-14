// The one floating dock: Today · Mail · Search · More (`⋯`, the More sheet) in a pill, and a separate
// round compose button. The Demo chip opens Settings. Remembers the last root tab for goBack().
// iOS 26: GlassView when the API is there, else a blurred paper pill; web: plain paper pill.
// Hides while scrolling down (useDockHider), comes back on scroll up.
import { useEffect, useState } from 'react';
import { Platform, Pressable, StyleSheet, View, type ViewStyle } from 'react-native';
import Animated, {
  useAnimatedScrollHandler, useAnimatedStyle, useSharedValue, withSpring, withTiming, type SharedValue,
} from 'react-native-reanimated';
import { useSafeAreaInsets } from 'react-native-safe-area-context';
import { router } from 'expo-router';
import { BlurView } from 'expo-blur';
import { GlassView, isGlassEffectAPIAvailable } from 'expo-glass-effect';
import { tabOf } from '../nav/back-core.ts';
import { setLastTab } from '../nav/last-tab';
import { MoreSheet } from '../sheets/More';
import { lift, spring, useTheme } from '../theme';
import { Icon } from './Icon';
import { T } from './T';

export type DockTab = 'today' | 'mail' | 'search';

export function useDockHider() {
  const hidden = useSharedValue(0);
  const last = useSharedValue(0);
  /** Scroll offset, for screens that pin part of their header (Mail's view strip). */
  const y = useSharedValue(0);
  const onScroll = useAnimatedScrollHandler((e) => {
    const off = e.contentOffset.y;
    y.value = off;
    const y0 = off;
    const dy = y0 - last.value;
    if (y0 < 32) hidden.value = 0;
    else if (dy > 6) hidden.value = 1;
    else if (dy < -6) hidden.value = 0;
    last.value = y0;
  });
  return { hidden, onScroll, y };
}

const DOCK_H = 54;
const DOCK_GAP = 12;

/** Dock height at the current font scale. */
function dockHeight(fontScale: number) {
  return DOCK_H * Math.min(Math.max(fontScale, 1), 1.2);
}

/** Bottom content inset for any scrolling screen under the floating dock: dock height + safe area
 * + its gap + a margin, so the last row ends clear of the dock and the compose button. */
export function useDockInset() {
  const insets = useSafeAreaInsets();
  const { fontScale } = useTheme();
  return Math.round(insets.bottom + DOCK_GAP + dockHeight(fontScale) + 28);
}

/** Old name of `useDockInset`. */
export const useDockSpace = useDockInset;

const STEPS = 14;

/** A soft paper fade at the bottom of the screen (transparent -> paper) so rows sink under the
 * dock instead of colliding with it. Absolute, never takes touches; put it last in the screen. */
export function DockScrim({ hidden, height }: { hidden?: SharedValue<number>; height?: number }) {
  const { c } = useTheme();
  const inset = useDockInset();
  const h = height ?? inset + 8;
  const anim = useAnimatedStyle(() => ({ opacity: withTiming(hidden && hidden.value ? 0.35 : 1, { duration: 220 }) }));
  return (
    <Animated.View pointerEvents="none" style={[{ position: 'absolute', left: 0, right: 0, bottom: 0, height: h }, anim]}>
      {Array.from({ length: STEPS }, (_, i) => {
        // ease-in curve: light at the top, solid paper over the last third
        const t = (i + 1) / STEPS;
        const o = Math.min(1, Math.pow(t, 1.6) * 1.15);
        return <View key={i} style={{ flex: 1, backgroundColor: c.bg, opacity: o }} />;
      })}
    </Animated.View>
  );
}

const glass = Platform.OS === 'ios' && isGlassEffectAPIAvailable();

function Surface({ style, children }: { style: ViewStyle; children: React.ReactNode }) {
  const { c, scheme } = useTheme();
  const edge = { borderWidth: StyleSheet.hairlineWidth * 2, borderColor: scheme === 'dark' ? c.line2 : c.edge };
  if (glass) return <GlassView glassEffectStyle="regular" style={[style, { overflow: 'hidden' }]}>{children}</GlassView>;
  if (Platform.OS === 'ios') {
    return (
      <BlurView intensity={60} tint={scheme === 'dark' ? 'dark' : 'light'} style={[style, edge, { overflow: 'hidden' }]}>
        {children}
      </BlurView>
    );
  }
  return <View style={[style, edge, lift(c, 2), { backgroundColor: c.dock }]}>{children}</View>;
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
  const h = dockHeight(fontScale);
  const padX = fontScale > 1.1 ? 11 : 15;
  const [more, setMore] = useState(false);
  useEffect(() => { setLastTab(tabOf(active)); }, [active]);
  return (
    <>
    <DockScrim hidden={hidden} />
    <Animated.View pointerEvents="box-none"
      style={[{ position: 'absolute', left: 0, right: 0, bottom: insets.bottom + DOCK_GAP, alignItems: 'center' }, anim]}>
      <View style={{ flexDirection: 'row', alignItems: 'center', gap: 10 }}>
        <Surface style={{ height: h, borderRadius: h, flexDirection: 'row', alignItems: 'center', paddingHorizontal: 6 }}>
          {demo ? (
            <Pressable accessibilityRole="button" accessibilityLabel="Demo, open settings" hitSlop={8}
              onPress={() => router.push('/settings' as never)}
              style={({ pressed }) => ({ marginLeft: 8, marginRight: 2, paddingHorizontal: 8, paddingVertical: 3, borderRadius: 99,
                backgroundColor: c.accSub, opacity: pressed ? 0.6 : 1 })}>
              <T v="eyebrow" c="accText" allowFontScaling={false} style={{ fontSize: 9.5, lineHeight: 12, letterSpacing: 1.2 }}>Demo</T>
            </Pressable>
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
          <Pressable accessibilityRole="button" accessibilityLabel="More" onPress={() => setMore(true)}
            style={({ pressed }) => ({ width: Math.max(44, h - 10), height: h, alignItems: 'center', justifyContent: 'center', opacity: pressed ? 0.6 : 1 })}>
            <Icon name="more" color={c.mut} size={18 * k} />
          </Pressable>
        </Surface>
        <Pressable accessibilityRole="button" accessibilityLabel="New mail" onPress={() => router.push('/compose' as never)}
          style={({ pressed }) => ({ width: h, height: h, borderRadius: h, backgroundColor: c.fg, alignItems: 'center',
            justifyContent: 'center', opacity: pressed ? 0.85 : 1, transform: [{ scale: pressed ? 0.96 : 1 }], ...lift(c, 2) })}>
          <Icon name="plus" color={c.bg} size={18} stroke={1.6} />
        </Pressable>
      </View>
    </Animated.View>
    <MoreSheet visible={more} onClose={() => setMore(false)} />
    </>
  );
}

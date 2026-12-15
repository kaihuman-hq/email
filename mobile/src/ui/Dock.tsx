// The one floating dock (dock-core.ts): a round Today / Mail toggle (it shows where it goes; on Search
// it closes the search), a search field (a tap opens Search, typed text goes along; on Search it is the
// live input) and the round compose button. More and the Demo chip live in the top action space
// (TopActions.tsx). Remembers the last root tab for goBack(). iOS 26: GlassView when the API is there,
// else blurred paper; web: plain paper. Hides while scrolling down (useDockHider), comes back on scroll
// up; rides above the keyboard.
import { useCallback, useEffect, useRef, useState } from 'react';
import { Platform, Pressable, StyleSheet, TextInput, View, type ViewStyle } from 'react-native';
import Animated, {
  useAnimatedKeyboard, useAnimatedScrollHandler, useAnimatedStyle, useSharedValue, withSpring, withTiming, type SharedValue,
} from 'react-native-reanimated';
import { useSafeAreaInsets } from 'react-native-safe-area-context';
import { router, useFocusEffect } from 'expo-router';
import { BlurView } from 'expo-blur';
import { GlassView, isGlassEffectAPIAvailable } from 'expo-glass-effect';
import { goBack } from '../nav/back';
import { tabOf } from '../nav/back-core.ts';
import { setLastTab } from '../nav/last-tab';
import { gutter, lift, spring, useTheme } from '../theme';
import { font } from '../theme/tokens';
import { searchHref, toggleFor, type DockTab } from './dock-core.ts';
import { Icon } from './Icon';

export type { DockTab };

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

/** The live search field on the Search screen; elsewhere the dock keeps its own text. */
export interface DockSearch { value: string; onChange: (q: string) => void; autoFocus?: boolean }

export function Dock({ active, hidden, search }: { active: DockTab; hidden?: SharedValue<number>; search?: DockSearch }) {
  const { c, reduceMotion, fontScale } = useTheme();
  const insets = useSafeAreaInsets();
  const kb = useAnimatedKeyboard();
  const lifted = insets.bottom + DOCK_GAP;
  const anim = useAnimatedStyle(() => {
    const h = hidden ? hidden.value : 0;
    const up = kb.height.value > 0 ? -Math.max(0, kb.height.value - lifted + DOCK_GAP) : 0;
    if (reduceMotion) return { opacity: withTiming(h && !up ? 0 : 1, { duration: 160 }), transform: [{ translateY: up }] };
    return { transform: [{ translateY: up || withSpring(h ? 140 : 0, spring) }], opacity: withTiming(h && !up ? 0 : 1, { duration: 220 }) };
  });
  const k = Math.min(Math.max(fontScale, 1), 1.2);
  const h = dockHeight(fontScale);
  const toggle = toggleFor(active);
  const [own, setOwn] = useState('');
  const field = useRef<React.ComponentRef<typeof TextInput>>(null);
  useEffect(() => { setLastTab(tabOf(active)); }, [active]);
  // Outside Search a tap on the field opens Search at once (its own field takes the focus), so no
  // keystroke lands in this field while the screen changes; `gone` stops a second push until this
  // screen is shown again.
  const gone = useRef(false);
  useFocusEffect(useCallback(() => { gone.current = false; }, []));
  const go = (href: string) => {
    if (gone.current) return;
    gone.current = true;
    setOwn('');
    field.current?.blur();
    router.push(href as never);
  };
  const open = (q: string) => {
    const href = searchHref(q);
    if (href) go(href);
  };
  const round = { width: h, height: h, borderRadius: h, alignItems: 'center', justifyContent: 'center' } as const;
  return (
    <>
    <DockScrim hidden={hidden} />
    <Animated.View pointerEvents="box-none"
      style={[{ position: 'absolute', left: gutter - 4, right: gutter - 4, bottom: lifted }, anim]}>
      <View style={{ flexDirection: 'row', alignItems: 'center', gap: 10 }}>
        <Surface style={round}>
          <Pressable accessibilityRole="button" accessibilityLabel={toggle.label} testID="dock-toggle"
            onPress={() => (toggle.href ? router.replace(toggle.href as never) : goBack())}
            style={({ pressed }) => [round, { opacity: pressed ? 0.6 : 1 }]}>
            <Icon name={toggle.icon} color={c.fg} size={19 * k} />
          </Pressable>
        </Surface>
        <Surface style={{ flex: 1, height: h, borderRadius: h, flexDirection: 'row', alignItems: 'center', paddingLeft: 16, paddingRight: 6, gap: 8 }}>
          <Icon name="search" color={c.mut} size={16 * k} />
          <TextInput ref={field} testID="dock-search"
            value={search ? search.value : own}
            onChangeText={search ? search.onChange : (t) => { setOwn(t); open(t); }}
            onSubmitEditing={search ? undefined : (e) => open(e.nativeEvent.text)}
            autoFocus={search?.autoFocus}
            onFocus={search ? undefined : () => go('/search')}
            placeholder="Search mail" accessibilityLabel="Search mail" placeholderTextColor={c.mut}
            autoCapitalize="none" autoCorrect={false} returnKeyType="search" clearButtonMode="while-editing"
            style={{ flex: 1, height: h, color: c.fg, fontFamily: font.sans, fontSize: 16 * k, outlineStyle: 'none' } as never} />
        </Surface>
        <Pressable accessibilityRole="button" accessibilityLabel="New mail" onPress={() => router.push('/compose' as never)}
          style={({ pressed }) => ({ ...round, backgroundColor: c.fg,
            opacity: pressed ? 0.85 : 1, transform: [{ scale: pressed ? 0.96 : 1 }], ...lift(c, 2) })}>
          <Icon name="plus" color={c.bg} size={18} stroke={1.6} />
        </Pressable>
      </View>
    </Animated.View>
    </>
  );
}

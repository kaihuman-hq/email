// The floating dock (the iOS reference look): a glass search pill over a tab bar of the root screens
// (dock-core.ts TABS: Today, Mail, Projects, Calendar; the active tab sits on a soft grey shape).
// The pill: search field + the round lime compose button. Outside Search a tap on the field opens Search
// (its own field takes the focus, typed text goes along); on Search it is the live field and the tab bar
// steps aside. Remembers the last root tab for goBack(). Hides while
// scrolling down (useDockHider), comes back on scroll up; rides above the keyboard.
import { useCallback, useEffect, useRef, useState } from 'react';
import { Pressable, TextInput, View } from 'react-native';
import Animated, {
  useAnimatedKeyboard, useAnimatedScrollHandler, useAnimatedStyle, useSharedValue, withSpring, withTiming, type SharedValue,
} from 'react-native-reanimated';
import { useSafeAreaInsets } from 'react-native-safe-area-context';
import { router, useFocusEffect } from 'expo-router';
import { goBack } from '../nav/back';
import { tabOf } from '../nav/back-core.ts';
import { setLastTab } from '../nav/last-tab';
import { brand, gutter, spring, useTheme } from '../theme';
import { font } from '../theme/tokens';
import { TABS, searchHref, type DockTab } from './dock-core.ts';
import { GlassSurface } from './Glass';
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

const DOCK_H = 58;
const TAB_H = 50;
const DOCK_GAP = 6;

/** Pill height at the current font scale. */
function dockHeight(fontScale: number) {
  return DOCK_H * Math.min(Math.max(fontScale, 1), 1.2);
}

/** Bottom content inset for any scrolling screen under the floating dock: pill + tab bar + safe area
 * + gaps + a margin, so the last row ends clear of the dock. */
export function useDockInset() {
  const insets = useSafeAreaInsets();
  const { fontScale } = useTheme();
  return Math.round(insets.bottom + DOCK_GAP + TAB_H + 10 + dockHeight(fontScale) + 24);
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
        // fade over the top half (over the pill), solid under the tab bar
        const t = (i + 1) / STEPS;
        const o = Math.min(1, Math.pow(t * 1.9, 1.4));
        return <View key={i} style={{ flex: 1, backgroundColor: c.bg, opacity: o }} />;
      })}
    </Animated.View>
  );
}

/** The live search field on the Search screen; elsewhere the field opens Search. */
export interface DockSearch { value: string; onChange: (q: string) => void; autoFocus?: boolean }

function Round({ children, fill, label, onPress }: { children: React.ReactNode; fill: string; label?: string; onPress?: () => void }) {
  const size = 42;
  return (
    <Pressable onPress={onPress} disabled={!onPress} accessibilityRole={onPress ? 'button' : undefined} accessibilityLabel={label}
      accessibilityElementsHidden={!onPress} importantForAccessibility={onPress ? 'auto' : 'no-hide-descendants'}
      style={({ pressed }) => ({ width: size, height: size, borderRadius: size, backgroundColor: fill, alignItems: 'center',
        justifyContent: 'center', opacity: pressed ? 0.7 : 1 })}>
      {children}
    </Pressable>
  );
}

function TabBar({ active }: { active: DockTab }) {
  const { c, scheme } = useTheme();
  const on = scheme === 'dark' ? '#323232' : '#e8e8e6';
  return (
    <View accessibilityRole="tablist" style={{ height: TAB_H, flexDirection: 'row', alignItems: 'center', justifyContent: 'space-around', marginTop: 10 }}>
      {TABS.map((t) => {
        const sel = t.tab === active;
        return (
          <Pressable key={t.tab} testID={`tab-${t.tab}`} accessibilityRole="tab" accessibilityLabel={t.label}
            accessibilityState={{ selected: sel }} aria-selected={sel}
            onPress={() => { if (!sel) router.replace(t.href as never); }}
            style={({ pressed }) => ({ width: 76, height: TAB_H, borderRadius: 18, alignItems: 'center', justifyContent: 'center',
              backgroundColor: sel ? on : 'transparent', opacity: pressed ? 0.6 : 1 })}>
            <Icon name={t.icon} color={sel ? c.fg : c.mut} size={22} stroke={1.6} />
          </Pressable>
        );
      })}
    </View>
  );
}

export function Dock({ active, hidden, search }: { active: DockTab; hidden?: SharedValue<number>; search?: DockSearch }) {
  const { c, scheme, reduceMotion, fontScale } = useTheme();
  const insets = useSafeAreaInsets();
  const kb = useAnimatedKeyboard();
  const lifted = insets.bottom + DOCK_GAP;
  const anim = useAnimatedStyle(() => {
    const h = hidden ? hidden.value : 0;
    const up = kb.height.value > 0 ? -Math.max(0, kb.height.value - lifted + DOCK_GAP + 8) : 0;
    if (reduceMotion) return { opacity: withTiming(h && !up ? 0 : 1, { duration: 160 }), transform: [{ translateY: up }] };
    return { transform: [{ translateY: up || withSpring(h ? 200 : 0, spring) }], opacity: withTiming(h && !up ? 0 : 1, { duration: 220 }) };
  });
  const k = Math.min(Math.max(fontScale, 1), 1.2);
  const h = dockHeight(fontScale);
  useEffect(() => { setLastTab(tabOf(active)); }, [active]);
  const chip = scheme === 'dark' ? '#3a3a3a' : '#efefed';
  const [own, setOwn] = useState('');
  const field = useRef<React.ComponentRef<typeof TextInput>>(null);
  // Outside Search a tap on the field opens Search at once (its own field takes the focus), so no
  // keystroke lands here while the screen changes; `gone` stops a second push until this screen shows again.
  const gone = useRef(false);
  useFocusEffect(useCallback(() => { gone.current = false; }, []));
  const go = (href: string) => {
    if (gone.current) return;
    gone.current = true;
    setOwn('');
    field.current?.blur();
    router.push(href as never);
  };
  const open = (q: string) => { const href = searchHref(q); if (href) go(href); };
  return (
    <>
    <DockScrim hidden={hidden} />
    <Animated.View pointerEvents="box-none"
      style={[{ position: 'absolute', left: gutter - 6, right: gutter - 6, bottom: lifted }, anim]}>
      <GlassSurface style={{ height: h, borderRadius: h, flexDirection: 'row', alignItems: 'center', paddingHorizontal: (h - 42) / 2, gap: 10 }}>
        <Round fill={chip}><Icon name="search" color={c.fg} size={17 * k} stroke={1.6} /></Round>
        <TextInput ref={field} testID="dock-search"
          value={search ? search.value : own}
          onChangeText={search ? search.onChange : (t) => { setOwn(t); open(t); }}
          onSubmitEditing={search ? undefined : (e) => open(e.nativeEvent.text)}
          autoFocus={search?.autoFocus}
          onFocus={search ? undefined : () => go('/search')}
          placeholder="Search mail" accessibilityLabel="Search mail" placeholderTextColor={c.mut}
          autoCapitalize="none" autoCorrect={false} returnKeyType="search" clearButtonMode="while-editing"
          style={{ flex: 1, minWidth: 0, width: 0, height: h, color: c.fg, fontFamily: font.sans, fontSize: 17 * k, outlineStyle: 'none' } as never} />
        {search ? (
          <Round fill={chip} label="Close search" onPress={() => goBack()}><Icon name="close" color={c.fg} size={15} stroke={1.6} /></Round>
        ) : (
          <Round fill={brand.lime} label="New mail" onPress={() => router.push('/compose' as never)}>
            <Icon name="plus" color={brand.ink} size={18} stroke={1.9} />
          </Round>
        )}
      </GlassSurface>
      {search ? null : <TabBar active={active} />}
    </Animated.View>
    </>
  );
}

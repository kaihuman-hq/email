// Top action space of the main screens (Today, Mail, Projects, Calendar, stacks): floating glass controls
// inside the scroll content, so they are only there at the top. Left: the round menu button (the drawer,
// Settings included) and the Demo chip; right: a glass pill with Search and the screen's own action
// (Select on lists).
import { useState } from 'react';
import { Pressable, View } from 'react-native';
import { router } from 'expo-router';
import { useSafeAreaInsets } from 'react-native-safe-area-context';
import { useSession } from '../data/session';
import { MoreSheet } from '../sheets/More';
import { useTheme } from '../theme';
import { Bar, IconButton } from './Bar';
import { GlassButton } from './Glass';
import { T } from './T';

export function DemoChip() {
  const { c } = useTheme();
  return (
    <Pressable accessibilityRole="button" accessibilityLabel="Demo, open settings" hitSlop={8}
      onPress={() => router.push('/settings' as never)}
      style={({ pressed }) => ({ marginLeft: 10, paddingHorizontal: 8, paddingVertical: 3, borderRadius: 99,
        backgroundColor: c.accSub, opacity: pressed ? 0.6 : 1 })}>
      <T v="eyebrow" c="accText" allowFontScaling={false} style={{ fontSize: 9.5, lineHeight: 12, letterSpacing: 1.2 }}>Demo</T>
    </Pressable>
  );
}

/** More (⋯) + the Demo chip in demo mode. */
export function MoreLeft() {
  const { mode } = useSession();
  const [open, setOpen] = useState(false);
  return (
    <View style={{ flexDirection: 'row', alignItems: 'center' }}>
      <GlassButton icon="menu" label="More" onPress={() => setOpen(true)} />
      {mode?.kind === 'demo' ? <DemoChip /> : null}
      <MoreSheet visible={open} onClose={() => setOpen(false)} />
    </View>
  );
}

/** Top action space of a main screen; `onBack` swaps More for a back chevron (stacks). */
export function TopActions({ right, onBack, backLabel }: { right?: React.ReactNode; onBack?: () => void; backLabel?: string }) {
  const search = <IconButton icon="search" label="Search" testID="top-search" onPress={() => router.push('/search' as never)} />;
  return <Bar left={onBack ? undefined : <MoreLeft />} onBack={onBack} backLabel={backLabel} right={<>{search}{right}</>} />;
}

/** Paper band over the status bar for screens whose top action space scrolls away, so content
 * that scrolls up never runs under the clock. Absolute, never takes touches; put it after the
 * scroller. A short fade under the band keeps the edge soft. */
export function StatusScrim() {
  const { c } = useTheme();
  const insets = useSafeAreaInsets();
  if (!insets.top) return null;
  return (
    <View pointerEvents="none" style={{ position: 'absolute', left: 0, right: 0, top: 0 }}>
      <View style={{ height: insets.top, backgroundColor: c.bg }} />
      {[0.7, 0.4, 0.15].map((o) => <View key={o} style={{ height: 3, backgroundColor: c.bg, opacity: o }} />)}
    </View>
  );
}

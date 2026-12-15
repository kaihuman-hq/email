// Top action space of the main screens (Today, Mail, stacks): no bar, no background, inside the scroll
// content so it is only there at the top. Left: More (the More sheet, Settings included) and the Demo
// chip; right: the screen's own action (Select on lists).
import { useState } from 'react';
import { Pressable, View } from 'react-native';
import { router } from 'expo-router';
import { useSession } from '../data/session';
import { MoreSheet } from '../sheets/More';
import { useTheme } from '../theme';
import { Bar, IconButton } from './Bar';
import { T } from './T';

export function DemoChip() {
  const { c } = useTheme();
  return (
    <Pressable accessibilityRole="button" accessibilityLabel="Demo, open settings" hitSlop={8}
      onPress={() => router.push('/settings' as never)}
      style={({ pressed }) => ({ marginLeft: 4, paddingHorizontal: 8, paddingVertical: 3, borderRadius: 99,
        backgroundColor: c.accSub, opacity: pressed ? 0.6 : 1 })}>
      <T v="eyebrow" c="accText" allowFontScaling={false} style={{ fontSize: 9.5, lineHeight: 12, letterSpacing: 1.2 }}>Demo</T>
    </Pressable>
  );
}

/** More (⋯) + the Demo chip in demo mode. */
export function MoreLeft() {
  const { c } = useTheme();
  const { mode } = useSession();
  const [open, setOpen] = useState(false);
  return (
    <View style={{ flexDirection: 'row', alignItems: 'center' }}>
      <IconButton icon="more" label="More" color={c.fg2} onPress={() => setOpen(true)} />
      {mode?.kind === 'demo' ? <DemoChip /> : null}
      <MoreSheet visible={open} onClose={() => setOpen(false)} />
    </View>
  );
}

/** Top action space of a main screen; `onBack` swaps More for a back chevron (stacks). */
export function TopActions({ right, onBack, backLabel }: { right?: React.ReactNode; onBack?: () => void; backLabel?: string }) {
  return <Bar left={onBack ? undefined : <MoreLeft />} onBack={onBack} backLabel={backLabel} right={right} />;
}

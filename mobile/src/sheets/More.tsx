// More menu (top-left ⋯ on Today / Mail / stacks): a full-height paper drawer that slides in from the left,
// where its button is. Account header, mail view tiles with counts, then tool cards grouped by purpose
// (src/nav/more-core.ts), Settings at the foot. A pick closes the drawer, then opens the route.
import { useEffect, useState } from 'react';
import { Modal, Pressable, ScrollView, StyleSheet, View, useWindowDimensions } from 'react-native';
import Animated, { Easing, runOnJS, useAnimatedStyle, useSharedValue, withTiming } from 'react-native-reanimated';
import { useSafeAreaInsets } from 'react-native-safe-area-context';
import { router } from 'expo-router';
import { useHome } from '../data/queries';
import { useSession } from '../data/session';
import {
  drawerGroups, drawerWidth, moreRows, rowLabel, tileFigure, tileLabel, viewTiles, type MoreRow, type ViewTile,
} from '../nav/more-core.ts';
import { lift, useTheme } from '../theme';
import { Icon, type IconName } from '../ui/Icon';
import { T } from '../ui/T';

const OPEN_MS = 260;
const CLOSE_MS = 200; // the drawer's slide out, so a modal route is not presented under it
const PAD = 20;

const ROW_ICON: Record<string, IconName> = {
  projects: 'clip', labels: 'flag', rules: 'check', activity: 'lines', calendar: 'clock', outbox: 'mail', sent: 'reply',
  spam: 'close', trash: 'trash', settings: 'gear', sweep: 'checkbox',
};
const ROW_HINT: Record<string, string> = {
  projects: 'Mail around one piece of work', labels: 'Your Gmail labels', rules: 'Smart rules and senders',
  activity: 'Heat map, arrivals, rules at work', calendar: 'The next two weeks', outbox: 'Scheduled, failed, drafts', sent: 'Mail you sent, newest first',
  spam: 'Caught by Gmail', trash: 'Deleted mail', sweep: 'Open mail in batches, one swipe each',
};

function host(base: string): string {
  try { return new URL(base).host; } catch { return base; }
}

function Header({ onClose }: { onClose: () => void }) {
  const { c } = useTheme();
  const { mode, meta } = useSession();
  const home = useHome().data;
  const demo = mode?.kind === 'demo';
  const name = demo ? 'Demo mailbox' : meta?.name || (mode?.kind === 'server' ? host(mode.base) : 'Mail');
  const line = home ? `${home.open.toLocaleString('en-US')} open · ${home.needs_you} need you` : undefined;
  return (
    <View style={{ paddingHorizontal: PAD, paddingBottom: 18, gap: 4 }}>
      <View style={{ flexDirection: 'row', alignItems: 'center', minHeight: 44 }}>
        <T v="eyebrow" c="mut" style={{ flex: 1 }}>kaihuman Mail</T>
        <Pressable onPress={onClose} accessibilityRole="button" accessibilityLabel="Close menu" hitSlop={6}
          style={({ pressed }) => ({ width: 40, height: 40, borderRadius: 40, marginRight: -8, alignItems: 'center',
            justifyContent: 'center', backgroundColor: pressed ? c.line : 'transparent' })}>
          <Icon name="close" color={c.fg2} size={16} />
        </Pressable>
      </View>
      <T v="title" numberOfLines={2}>{name}</T>
      <View style={{ flexDirection: 'row', alignItems: 'center', gap: 8 }}>
        {demo ? (
          <View style={{ paddingHorizontal: 8, paddingVertical: 2, borderRadius: 99, backgroundColor: c.accSub }}>
            <T v="eyebrow" c="accText" style={{ fontSize: 9.5, lineHeight: 12 }}>Demo</T>
          </View>
        ) : null}
        {line ? <T v="meta" c="mut">{line}</T> : null}
      </View>
    </View>
  );
}

function Tile({ t, onPick }: { t: ViewTile; onPick: (route: string, replace: boolean) => void }) {
  const { c, scheme } = useTheme();
  const hot = t.view === 'screener' ? t.total > 0 : t.unread > 0;
  return (
    <Pressable onPress={() => onPick(t.route, t.view !== 'screener')} accessibilityRole="button" accessibilityLabel={tileLabel(t)}
      style={({ pressed }) => ({
        flexGrow: 1, flexBasis: t.big ? '46%' : '30%', minHeight: t.big ? 104 : 72,
        borderRadius: t.big ? 20 : 16, padding: t.big ? 14 : 12, justifyContent: 'space-between',
        backgroundColor: t.big && hot ? c.accSub : c.card,
        borderWidth: scheme === 'dark' ? 1 : StyleSheet.hairlineWidth * 2, borderColor: c.edge,
        ...(t.big ? lift(c, 1) : null), opacity: pressed ? 0.7 : 1, transform: [{ scale: pressed ? 0.98 : 1 }],
      })}>
      <View style={{ flexDirection: 'row', alignItems: 'center', gap: 6 }}>
        {hot && !t.big ? <View style={{ width: 6, height: 6, borderRadius: 3, backgroundColor: c.mark, borderWidth: 1, borderColor: c.markEdge }} /> : null}
        <T v={t.big ? 'numeral' : 'headline'} c={t.big && hot ? 'accText' : hot ? 'fg' : 'mut'}>{tileFigure(t)}</T>
      </View>
      <T v={t.big ? 'ui' : 'small'} weight="medium" c={t.big ? 'fg' : 'fg2'} numberOfLines={1}>{t.label}</T>
    </Pressable>
  );
}

function ToolRow({ row, first, onPick }: { row: MoreRow; first: boolean; onPick: (r: MoreRow) => void }) {
  const { c } = useTheme();
  return (
    <Pressable onPress={row.ready ? () => onPick(row) : undefined} disabled={!row.ready}
      accessibilityRole="button" accessibilityLabel={rowLabel(row)} accessibilityState={{ disabled: !row.ready }}
      style={({ pressed }) => ({ minHeight: 60, paddingHorizontal: 14, paddingVertical: 10, flexDirection: 'row', alignItems: 'center',
        gap: 12, backgroundColor: pressed ? c.paper2 : 'transparent',
        borderTopWidth: first ? 0 : StyleSheet.hairlineWidth, borderTopColor: c.line })}>
      <View style={{ width: 34, height: 34, borderRadius: 11, backgroundColor: c.paper2, alignItems: 'center', justifyContent: 'center' }}>
        <Icon name={ROW_ICON[row.key] ?? 'more'} color={c.fg2} size={16} />
      </View>
      <View style={{ flex: 1 }}>
        <T v="ui" weight="medium" c={row.ready ? 'fg' : 'mut'}>{row.label}</T>
        <T v="small" c="mut" numberOfLines={1}>{row.ready ? ROW_HINT[row.key] ?? '' : 'Coming soon'}</T>
      </View>
      {row.badge ? (
        <View style={{ minWidth: 22, paddingHorizontal: 7, paddingVertical: 2, borderRadius: 99, backgroundColor: c.bad, alignItems: 'center' }}>
          <T v="small" weight="semi" style={{ color: c.bg }}>{String(row.badge)}</T>
        </View>
      ) : <T v="meta" c="mut">›</T>}
    </Pressable>
  );
}

function Group({ title, children }: { title: string; children: React.ReactNode }) {
  const { c, scheme } = useTheme();
  return (
    <View style={{ paddingHorizontal: PAD, gap: 8 }}>
      <T v="eyebrow" c="mut" accessibilityRole="header">{title}</T>
      <View style={{ borderRadius: 18, backgroundColor: c.card, overflow: 'hidden',
        borderWidth: scheme === 'dark' ? 1 : StyleSheet.hairlineWidth * 2, borderColor: c.edge }}>{children}</View>
    </View>
  );
}

export function MoreSheet({ visible, onClose }: { visible: boolean; onClose: () => void }) {
  const { c, reduceMotion } = useTheme();
  const insets = useSafeAreaInsets();
  const { width } = useWindowDimensions();
  const w = drawerWidth(width);
  const counts = useHome().data?.counts;
  const [mounted, setMounted] = useState(visible);
  const p = useSharedValue(0);

  useEffect(() => {
    if (visible) {
      setMounted(true);
      p.value = withTiming(1, { duration: OPEN_MS, easing: Easing.out(Easing.cubic) });
    } else if (mounted) {
      p.value = withTiming(0, { duration: CLOSE_MS - 20, easing: Easing.in(Easing.cubic) }, (fin) => { if (fin) runOnJS(setMounted)(false); });
    }
  }, [visible]); // eslint-disable-line react-hooks/exhaustive-deps

  const back = useAnimatedStyle(() => ({ opacity: p.value }));
  const panel = useAnimatedStyle(() => reduceMotion
    ? { opacity: p.value }
    : { transform: [{ translateX: (p.value - 1) * (w + 24) }] });

  const go = (route: string, replace = false) => {
    onClose();
    setTimeout(() => (replace ? router.replace(route as never) : router.push(route as never)), CLOSE_MS);
  };
  const rows = moreRows(counts);
  const settings = rows.find((r) => r.key === 'settings');

  if (!mounted) return null;
  return (
    <Modal transparent visible animationType="none" onRequestClose={onClose} statusBarTranslucent>
      <Animated.View style={[StyleSheet.absoluteFill, { backgroundColor: c.scrim }, back]}>
        <Pressable style={StyleSheet.absoluteFill} onPress={onClose} accessibilityLabel="Close menu" />
      </Animated.View>
      <Animated.View accessibilityViewIsModal accessibilityLabel="Menu" style={[{
        position: 'absolute', left: 0, top: 0, bottom: 0, width: w, backgroundColor: c.bg,
        borderTopRightRadius: 28, borderBottomRightRadius: 28, overflow: 'hidden',
        borderRightWidth: StyleSheet.hairlineWidth, borderRightColor: c.edge, ...lift(c, 2),
      }, panel]}>
        <ScrollView contentContainerStyle={{ paddingTop: insets.top + 6, paddingBottom: insets.bottom + 28, gap: 22 }}>
          <Header onClose={onClose} />
          <View style={{ paddingHorizontal: PAD, gap: 8 }}>
            <T v="eyebrow" c="mut" accessibilityRole="header">Mail</T>
            <View style={{ flexDirection: 'row', flexWrap: 'wrap', gap: 10 }}>
              {viewTiles(counts).map((t) => <Tile key={t.view} t={t} onPick={go} />)}
            </View>
          </View>
          {drawerGroups(rows).map((g) => (
            <Group key={g.key} title={g.title}>
              {g.rows.map((r, i) => <ToolRow key={r.key} row={r} first={i === 0} onPick={(x) => go(x.route)} />)}
            </Group>
          ))}
          {settings ? (
            <View style={{ paddingHorizontal: PAD }}>
              <Pressable onPress={() => go(settings.route)} accessibilityRole="button" accessibilityLabel={rowLabel(settings)}
                style={({ pressed }) => ({ flexDirection: 'row', alignItems: 'center', gap: 12, padding: 14, borderRadius: 18,
                  backgroundColor: pressed ? c.line : c.paper2 })}>
                <Icon name="gear" color={c.fg} size={18} />
                <View style={{ flex: 1 }}>
                  <T v="ui" weight="semi">Settings</T>
                  <T v="small" c="mut">Account, notifications, look, lock</T>
                </View>
                <T v="meta" c="mut">›</T>
              </Pressable>
            </View>
          ) : null}
        </ScrollView>
      </Animated.View>
    </Modal>
  );
}

// Mail list: large title + a strip of view pills (ViewStrip; the strip pins under the status bar once
// the title scrolls away). The title still opens the shelf with counts. The choice is remembered.
// Rows, stack rows (-> /stack), keyset paging, empty state.
import { useState } from 'react';
import Animated, { FadeIn, FadeOut, useAnimatedReaction } from 'react-native-reanimated';
import { scheduleOnRN } from 'react-native-worklets';
import type { View as MailViewName } from '../src/api/types';
import { Pressable, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';
import { router, useLocalSearchParams } from 'expo-router';
import { useEffect } from 'react';
import { useHome } from '../src/data/queries';
import { useLastView } from '../src/data/prefs';
import { useSession } from '../src/data/session';
import { gutter, useTheme } from '../src/theme';
import { Dock, useDockHider } from '../src/ui/Dock';
import { IconButton } from '../src/ui/Bar';
import { Hairline } from '../src/ui/Hairline';
import { MailList } from '../src/ui/MailList';
import { Sheet, SheetItem } from '../src/ui/Sheet';
import { UnreadDot } from '../src/ui/Row';
import { ViewStrip } from '../src/ui/ViewStrip';
import { T } from '../src/ui/T';
import { SHELF, VIEW_TITLE, isView } from '../src/ui/views';
import { Bar } from '../src/ui/Bar';
import { ViewList } from '../src/lists/ViewList';
import { goBack } from '../src/nav/back';

const EXTRA = ['spam', 'trash', 'label', 'project'] as const;
type Extra = (typeof EXTRA)[number];

/** Spam / Trash / label / project: flat list with a title bar and back, no dock, no last-view pref. */
function ExtraList({ view, l, p }: { view: Extra; l?: string; p?: string }) {
  const { c } = useTheme();
  const title = view === 'spam' ? 'Spam' : view === 'trash' ? 'Trash' : view === 'label' ? (l ?? 'Label') : (p ?? 'Project');
  return (
    <View style={{ flex: 1, backgroundColor: c.bg }}>
      <Bar onBack={() => goBack('/today')} title={<T v="ui" weight="semi" numberOfLines={1} accessibilityRole="header">{title}</T>} />
      <ViewList key={`${view}:${l ?? p ?? ''}`} view={view} l={l} p={p} />
    </View>
  );
}

export default function List() {
  const q = useLocalSearchParams<{ view?: string; l?: string; p?: string }>();
  if ((EXTRA as readonly string[]).includes(q.view ?? '')) return <ExtraList view={q.view as Extra} l={q.l} p={q.p} />;
  return <MailListScreen />;
}

function MailListScreen() {
  const { c } = useTheme();
  const insets = useSafeAreaInsets();
  const params = useLocalSearchParams<{ view?: string }>();
  const { mode } = useSession();
  const [last, setLast] = useLastView();
  useEffect(() => { if (isView(params.view) && params.view !== last) setLast(params.view); }, [params.view]); // eslint-disable-line react-hooks/exhaustive-deps
  const view = isView(params.view) ? params.view : last;
  const home = useHome().data;
  const [shelf, setShelf] = useState(false);
  const { hidden, onScroll, y } = useDockHider();
  const counts = home?.counts ?? {};
  // Header-relative top of the strip; past it (under the status bar) the sticky copy shows.
  const [stripAt, setStripAt] = useState(0);
  const [stuck, setStuck] = useState(false);
  useAnimatedReaction(() => stripAt > 0 && y.value > stripAt - insets.top, (now, prev) => {
    if (now !== prev) scheduleOnRN(setStuck, now);
  }, [stripAt, insets.top]);
  const select = (v: MailViewName, route?: string) => {
    if (route) { router.push(route as never); return; }
    if (v === view) return;
    // The new list starts at the top: drop the sticky copy and the old scroll offset.
    y.value = 0; setStuck(false);
    setLast(v);
    if (params.view) router.setParams({ view: v });
  };

  const header = (total: number | undefined) => {
    const unread = counts[view]?.unread ?? 0;
    const n = total ?? counts[view]?.total;
    return (
      <View style={{ paddingTop: insets.top + 26, paddingBottom: 14 }}>
        <View style={{ position: 'absolute', top: insets.top + 4, right: gutter - 10, zIndex: 2 }}>
          <IconButton icon="gear" label="Settings" color={c.mut} onPress={() => router.push('/settings')} />
        </View>
      <View style={{ paddingHorizontal: gutter, paddingBottom: 14, gap: 2 }}>
        <T v="eyebrow" c="mut">Mail</T>
        <Pressable onPress={() => setShelf(true)} accessibilityRole="button" accessibilityLabel={`${VIEW_TITLE[view]}, choose another view`}
          style={({ pressed }) => ({ alignSelf: 'flex-start', opacity: pressed ? 0.6 : 1 })}>
          <T v="display" style={{ fontSize: 38, lineHeight: 44, letterSpacing: -0.7 }}>{VIEW_TITLE[view]}</T>
        </Pressable>
        {typeof n === 'number' ? (
          <View style={{ flexDirection: 'row', alignItems: 'center', gap: 8, marginTop: 4 }}>
            <T v="meta" c="mut">{`${n.toLocaleString('en-US')} ${n === 1 ? 'conversation' : 'conversations'}`}</T>
            {unread ? (
              <>
                <View style={{ marginLeft: 4 }}><UnreadDot /></View>
                <T v="meta" c="fg2">{`${unread} unread`}</T>
              </>
            ) : null}
          </View>
        ) : null}
      </View>
      <View onLayout={(e) => setStripAt(e.nativeEvent.layout.y)}
        accessibilityElementsHidden={stuck} importantForAccessibility={stuck ? 'no-hide-descendants' : 'auto'}>
        <ViewStrip counts={counts} active={view} onSelect={select} />
      </View>
      </View>
    );
  };

  return (
    <View style={{ flex: 1, backgroundColor: c.bg }}>
      <MailList key={view} view={view} header={header} onScroll={onScroll} />
      {stuck ? (
        <Animated.View entering={FadeIn.duration(120)} exiting={FadeOut.duration(120)}
          style={{ position: 'absolute', left: 0, right: 0, top: 0, paddingTop: insets.top + 6, paddingBottom: 8,
            backgroundColor: c.bg, borderBottomWidth: 1, borderBottomColor: c.line }}>
          <ViewStrip counts={counts} active={view} onSelect={select} />
        </Animated.View>
      ) : null}
      <Dock active="mail" hidden={hidden} demo={mode?.kind === 'demo'} />
      <Sheet visible={shelf} onClose={() => setShelf(false)}>
        {SHELF.map((group, gi) => (
          <View key={gi}>
            {gi ? <View style={{ paddingVertical: 6 }}><Hairline inset={gutter} right={gutter} /></View> : null}
            {group.map((v) => {
              const ct = counts[v];
              return (
                <SheetItem key={v} label={VIEW_TITLE[v]} selected={v === view}
                  value={ct ? (ct.unread ? `${ct.unread} new · ${ct.total.toLocaleString('en-US')}` : ct.total.toLocaleString('en-US')) : undefined}
                  onPress={() => { setShelf(false); select(v); }} />
              );
            })}
          </View>
        ))}
      </Sheet>
    </View>
  );
}

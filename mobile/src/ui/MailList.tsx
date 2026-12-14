// The list body shared by Mail and Stack: rows, stack rows, keyset paging on end reached, pull to
// refresh, the dock hider, row leave 180 ms and the list closing the gap.
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { AccessibilityInfo, RefreshControl, View } from 'react-native';
import Animated from 'react-native-reanimated';
import { router } from 'expo-router';
import type { Container, Item, View as MailView } from '../api/types';
import { useList } from '../data/queries';
import { SwipeRow } from '../gestures/SwipeRow';
import { listLayout, rowExit, useTheme } from '../theme';
import { act, done, later } from './acts';
import { haptics } from '../actions/haptics';
import { Bar, type BarAct } from '../select/Bar';
import { announce, bulkOps, labelLists, toggleSel } from '../select/select-core.ts';
import { pickOps } from '../sheets/picker-core.ts';
import { BottomSheet, SheetRow } from '../sheets/BottomSheet';
import { LabelPicker } from '../sheets/LabelPicker';
import { Move } from '../sheets/Move';
import { useDockHider, useDockInset } from './Dock';
import { Empty } from './Empty';
import { Hairline } from './Hairline';
import { ROW_TEXT_INSET, Row } from './Row';
import { StackRow } from './StackRow';
import { T } from './T';
import { setQueue } from './queue';
import { VIEW_EMPTY } from './views';

const keyOf = (i: Item) => (i.t === 'stack' ? `s:${i.key}` : i.id);

export function MailList({ view, stack, header, onScroll, emptyText }: {
  view: MailView; stack?: string; header: (total: number | undefined) => React.ReactElement; emptyText?: string;
  onScroll?: ReturnType<typeof useDockHider>['onScroll'];
}) {
  const { c, reduceMotion } = useTheme();
  const q = useList(view, stack);
  const space = useDockInset();
  const [pulling, setPulling] = useState(false);
  const [sel, setSel] = useState<string[]>([]);
  const [sheet, setSheet] = useState<null | 'move' | 'label' | 'more'>(null);
  const selecting = sel.length > 0;
  const items = useMemo(() => q.data?.pages.flatMap((p) => p.items) ?? [], [q.data]);
  const total = q.data?.pages[0]?.total;

  const selRef = useRef(sel);
  selRef.current = sel;
  // Side effects stay out of the updater (it may run twice in strict mode).
  const pick = useCallback((id: string) => {
    const cur = selRef.current;
    const n = toggleSel(cur, id);
    selRef.current = n;
    setSel(n);
    if (cur.length === 0) haptics.armed();
    AccessibilityInfo.announceForAccessibility(announce(n.length));
  }, []);
  const threadItems = useMemo(() => items.filter((i) => i.t === 'thread') as never[], [items]);
  const lists = useMemo(() => labelLists(threadItems, sel), [threadItems, sel]);
  // Spam is not a quiet act: the first tap arms ("Tap again to mark as spam"), the second marks.
  const [spamArmed, setSpamArmed] = useState(false);
  useEffect(() => {
    if (!spamArmed) return;
    const t = setTimeout(() => setSpamArmed(false), 4000);
    return () => clearTimeout(t);
  }, [spamArmed]);
  useEffect(() => { if (sheet !== 'more') setSpamArmed(false); }, [sheet]);
  const end = useCallback(() => { selRef.current = []; setSel([]); setSheet(null); AccessibilityInfo.announceForAccessibility(announce(0)); }, []);
  const bulk = useCallback((a: Parameters<typeof bulkOps>[0]) => { const b = bulkOps(a, sel, view); act(b.ops, b.label); end(); }, [sel, view, end]);
  const onBar = (a: BarAct) => {
    if (a === 'done') bulk('done');
    else if (a === 'delete') bulk('trash');
    else setSheet(a);
  };
  const plain = (ops: Parameters<typeof act>[0], label: string) => {
    if (!ops.length) { setSheet(null); return; }
    act(ops, label); end();
  };
  const spam = () => {
    if (!spamArmed) { haptics.warning(); setSpamArmed(true); return; }
    setSpamArmed(false);
    plain([{ op: 'spam', ids: sel }], 'Marked as spam');
  };

  const open = useCallback((item: Item) => {
    if (item.t === 'stack') {
      router.push({ pathname: '/stack', params: { key: item.key, view, title: item.title } });
      return;
    }
    setQueue(items.filter((i) => i.t === 'thread').map((i) => (i as { id: string }).id));
    router.push({ pathname: '/thread/[id]', params: { id: item.id, view } });
  }, [items, view]);

  const refresh = useCallback(async () => {
    setPulling(true);
    try { await q.refetch(); } finally { setPulling(false); }
  }, [q]);

  // Hairlines only between two thread rows: a stack is its own paper card.
  const renderItem = useCallback(({ item, index }: { item: Item; index: number }) => (
    <Animated.View exiting={rowExit(reduceMotion)}>
      {index > 0 && item.t === 'thread' && items[index - 1]?.t === 'thread' ? <Hairline inset={ROW_TEXT_INSET} /> : null}
      {item.t === 'thread' && selecting ? (
        <Row thread={item} selecting selected={sel.includes(item.id)} onSelect={() => pick(item.id)} />
      ) : (
        <SwipeRow item={item} onDone={() => done(item, view)} onLater={() => later(item)}>
          {item.t === 'stack'
            ? <StackRow stack={item} onPress={() => open(item)} />
            : <Row thread={item} onPress={() => open(item)} selected={sel.includes(item.id)} onSelect={() => pick(item.id)} />}
        </SwipeRow>
      )}
    </Animated.View>
  ), [items, open, reduceMotion, view, selecting, sel, pick]);

  return (
    <View style={{ flex: 1 }}>
    <Animated.FlatList
      data={items}
      extraData={sel}
      keyExtractor={keyOf}
      renderItem={renderItem}
      itemLayoutAnimation={listLayout(reduceMotion)}
      ListHeaderComponent={header(total)}
      ListEmptyComponent={q.isPending ? undefined : q.isError
        ? <Empty title="Mail is out of reach." lines={['Check the connection, then pull to try again.']} action="Try again" onAction={refresh} />
        : <Empty title={emptyText ?? VIEW_EMPTY[view]} lines={!stack && ['needs-answer', 'waiting', 'feed', 'paper-trail'].includes(view) ? ['New mail lands here on its own.'] : []} />}
      ListFooterComponent={q.isFetchingNextPage ? <T v="meta" c="mut" center style={{ padding: 20 }}>Loading more…</T> : undefined}
      onEndReachedThreshold={0.6}
      onEndReached={() => { if (q.hasNextPage && !q.isFetchingNextPage) q.fetchNextPage(); }}
      onScroll={onScroll}
      scrollEventThrottle={16}
      contentContainerStyle={{ paddingBottom: space + (selecting ? 120 : 0) }}
      refreshControl={<RefreshControl refreshing={pulling} onRefresh={refresh} tintColor={c.mut} />}
      style={{ flex: 1, backgroundColor: c.bg }}
    />
    {selecting ? <Bar n={sel.length} onAct={onBar} onCancel={end} /> : null}
    <Move open={sheet === 'move'} onClose={() => setSheet(null)}
      onMove={(to: Container) => bulk({ move: to })} onDelete={() => bulk('trash')} />
    <LabelPicker open={sheet === 'label'} onClose={() => setSheet(null)}
      lists={lists}
      onDone={(d) => plain(pickOps('label', sel, d), 'Labels updated')} />
    <BottomSheet open={sheet === 'more'} onClose={() => setSheet(null)} title="More">
      <SheetRow label="Mark read" onPress={() => plain([{ op: 'read', ids: sel }], 'Marked read')} />
      <SheetRow label="Mark unread" onPress={() => plain([{ op: 'unread', ids: sel }], 'Marked unread')} />
      <SheetRow label="Spam" danger sub={spamArmed ? 'Tap again to mark as spam' : undefined} onPress={spam} />
      <SheetRow label="Mute" onPress={() => plain([{ op: 'mute', ids: sel, on: true }], 'Muted')} />
    </BottomSheet>
    </View>
  );
}

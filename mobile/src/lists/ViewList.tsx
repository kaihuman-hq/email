// Flat list for the View2 views (spam, trash, label, project): keyset paging, pull to refresh,
// right swipe = Not spam / Restore (spam, trash) or Done (label, project). No left action: uncontrolled SwipeRow (no `parked`) springs a left commit back.
// Sent: no swipes (a move does not take a thread out of Sent); rows read "To: …"; select for Delete.
import { useCallback, useMemo, useState } from 'react';
import { RefreshControl } from 'react-native';
import Animated from 'react-native-reanimated';
import { router } from 'expo-router';
import type { Item, Op } from '../api/types';
import type { View2 } from '../api/types-triage';
import { runOps } from '../actions/run';
import { refreshAfterActions, useList2 } from '../data/queries';
import { SwipeRow } from '../gestures/SwipeRow';
import { listLayout, rowExit, useTheme } from '../theme';
import { done, trash } from '../ui/acts';
import { useDockInset } from '../ui/Dock';
import { Empty } from '../ui/Empty';
import { Hairline } from '../ui/Hairline';
import { ROW_TEXT_INSET, Row } from '../ui/Row';
import { T } from '../ui/T';
import { setQueue } from '../ui/queue';
import { SelectButton } from '../select/SelectButton';
import { useSelection } from '../select/useSelection';
import { View } from 'react-native';

export const VIEW2_EMPTY: Partial<Record<View2, string>> = {
  spam: 'No spam. Gmail keeps it 30 days.',
  trash: 'Trash is empty.',
  sent: 'Nothing sent yet.',
  label: 'Nothing under this label.',
  project: 'No conversations in this project yet.',
};

export function ViewList({ view, l, p, header }: {
  view: 'spam' | 'trash' | 'sent' | 'label' | 'project'; l?: string; p?: string; header?: (select: React.ReactNode) => React.ReactElement;
}) {
  const { c, reduceMotion } = useTheme();
  const q = useList2(view, { l, p });
  const space = useDockInset();
  const [pulling, setPulling] = useState(false);
  const items = useMemo(() => q.data?.pages.flatMap((pg) => pg.items) ?? [], [q.data]);
  const rows = useMemo(() => items.filter((i) => i.t === 'thread'), [items]);
  const S = useSelection({ view, items: rows });
  const mover = view === 'spam' || view === 'trash';
  const doneLabel = view === 'spam' ? 'Not spam' : view === 'trash' ? 'Restore' : 'Done';

  const open = useCallback((item: Item) => {
    if (item.t !== 'thread') return;
    setQueue(items.filter((i) => i.t === 'thread').map((i) => (i as { id: string }).id));
    router.push({ pathname: '/thread/[id]', params: { id: item.id, view } } as never);
  }, [items, view]);

  const commit = useCallback(async (item: Item) => {
    if (item.t !== 'thread') return;
    if (!mover) { done(item, item.container); return; }
    const ops: Op[] = [{ op: view === 'spam' ? 'not_spam' : 'untrash', ids: [item.id] }];
    try { refreshAfterActions(await runOps(ops, view === 'spam' ? 'Not spam' : 'Restored')); } catch { /* pill shows it */ }
  }, [mover, view]);

  const refresh = useCallback(async () => {
    setPulling(true);
    try { await q.refetch(); } finally { setPulling(false); }
  }, [q]);

  const renderItem = useCallback(({ item, index }: { item: Item; index: number }) => (
    <Animated.View exiting={rowExit(reduceMotion)}>
      {index > 0 ? <Hairline inset={ROW_TEXT_INSET} /> : null}
      {view === 'sent' && item.t === 'thread' && !S.selecting ? (
        <Row thread={item} onPress={() => open(item)} selected={S.isSel(item.id)} onSelect={() => S.pick(item.id)} />
      ) : S.selecting && item.t === 'thread' ? (
        <Row thread={item} selecting selected={S.isSel(item.id)} onSelect={() => S.pick(item.id)} />
      ) : (
        <SwipeRow item={item} doneLabel={doneLabel} onDone={() => commit(item)} onLater={() => {}} onDelete={mover ? undefined : () => trash(item)}>
          {item.t === 'thread' ? <Row thread={item} onPress={() => open(item)} selected={S.isSel(item.id)} onSelect={() => S.pick(item.id)} /> : <></>}
        </SwipeRow>
      )}
    </Animated.View>
  ), [commit, doneLabel, mover, open, reduceMotion, view, S.selecting, S.sel, S.pick]);

  return (
    <View style={{ flex: 1 }}>
    <Animated.FlatList
      extraData={S.sel}
      data={rows}
      keyExtractor={(i) => (i as { id: string }).id}
      renderItem={renderItem}
      itemLayoutAnimation={listLayout(reduceMotion)}
      ListHeaderComponent={header?.(!S.selecting && items.length > 0 ? <SelectButton onPress={S.enter} /> : null)}
      ListEmptyComponent={q.isPending ? undefined : q.isError
        ? <Empty title="Mail is out of reach." lines={['Check the connection, then pull to try again.']} action="Try again" onAction={refresh} />
        : <Empty title={VIEW2_EMPTY[view] ?? 'Nothing here.'} />}
      ListFooterComponent={q.isFetchingNextPage ? <T v="meta" c="mut" center style={{ padding: 20 }}>Loading more…</T> : undefined}
      onEndReachedThreshold={0.6}
      onEndReached={() => { if (q.hasNextPage && !q.isFetchingNextPage) q.fetchNextPage(); }}
      contentContainerStyle={{ paddingBottom: space + (S.selecting ? 120 : 0) }}
      refreshControl={<RefreshControl refreshing={pulling} onRefresh={refresh} tintColor={c.mut} />}
      style={{ flex: 1, backgroundColor: c.bg }}
    />
    {S.layer}
    </View>
  );
}

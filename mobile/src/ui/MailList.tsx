// The list body shared by Mail and Stack: rows, stack rows, keyset paging on end reached, pull to
// refresh, the dock hider, row leave 180 ms and the list closing the gap.
import { useCallback, useMemo, useState } from 'react';
import { RefreshControl } from 'react-native';
import Animated from 'react-native-reanimated';
import { router } from 'expo-router';
import type { Item, View as MailView } from '../api/types';
import { useList } from '../data/queries';
import { SwipeRow } from '../gestures/SwipeRow';
import { listLayout, rowExit, useTheme } from '../theme';
import { done, later } from './acts';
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
  const items = useMemo(() => q.data?.pages.flatMap((p) => p.items) ?? [], [q.data]);
  const total = q.data?.pages[0]?.total;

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
      <SwipeRow item={item} onDone={() => done(item, view)} onLater={() => later(item)}>
        {item.t === 'stack'
          ? <StackRow stack={item} onPress={() => open(item)} />
          : <Row thread={item} onPress={() => open(item)} />}
      </SwipeRow>
    </Animated.View>
  ), [items, open, reduceMotion, view]);

  return (
    <Animated.FlatList
      data={items}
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
      contentContainerStyle={{ paddingBottom: space }}
      refreshControl={<RefreshControl refreshing={pulling} onRefresh={refresh} tintColor={c.mut} />}
      style={{ flex: 1, backgroundColor: c.bg }}
    />
  );
}

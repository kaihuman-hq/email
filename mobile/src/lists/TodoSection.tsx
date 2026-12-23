// To do on top of the Mail list: a card with the title and count (tap folds it), up to TODO_CAP compact
// rows (check circle, subject, sender · time) and "All N to-dos" to the To do view. Tap opens the
// thread; the check or a right swipe completes the to-do (op `done`, like desktop: To do complete =
// Done); left swipe = Later / Delete. Hidden when empty and in the To do view (todo-core.ts).
import { memo, useMemo, useState } from 'react';
import { Pressable, View } from 'react-native';
import Animated from 'react-native-reanimated';
import { router } from 'expo-router';
import type { Thread, View as MailView } from '../api/types';
import { useList } from '../data/queries';
import { SwipeRow } from '../gestures/SwipeRow';
import { gutter, listLayout, rowExit, useTheme } from '../theme';
import { rowTime } from '../time-core';
import { done, later, trash } from '../ui/acts';
import { Card } from '../ui/Card';
import { tzo, useNow } from '../ui/clock';
import { Icon } from '../ui/Icon';
import { rowHead } from '../ui/dev-core';
import { T } from '../ui/T';
import { setQueue } from '../ui/queue';
import { todoSection } from './todo-core.ts';

const TodoRow = memo(function TodoRow({ thread, onOpen }: { thread: Thread; onOpen: () => void }) {
  const { c, fontScale } = useTheme();
  const now = useNow();
  const head = rowHead(thread);
  const time = rowTime(thread.at, now, tzo());
  const box = 22 * Math.min(fontScale, 1.4);
  return (
    <Pressable onPress={onOpen} testID={`todo-row-${thread.id}`} accessibilityRole="button"
      accessibilityLabel={`To do. ${head.subject}. ${head.sender}. ${time}`}
      style={({ pressed }) => ({ flexDirection: 'row', alignItems: 'center', gap: 12, paddingHorizontal: gutter - 4,
        paddingVertical: 10, backgroundColor: pressed ? c.paper2 : c.card })}>
      <Pressable accessible={false} testID={`todo-check-${thread.id}`} hitSlop={10} onPress={() => done(thread, 'todos')}
        style={{ width: box, height: box, borderRadius: box / 2, borderWidth: 1.5, borderColor: c.line2,
          alignItems: 'center', justifyContent: 'center' }}>
        <Icon name="check" color={c.mut} size={box * 0.5} />
      </Pressable>
      <View style={{ flex: 1, gap: 1 }}>
        <T v="subject" c="fg" weight={thread.unread ? 'medium' : 'regular'} numberOfLines={1}>{head.subject}</T>
        <T v="time" c="mut" numberOfLines={1}>{`${head.sender} · ${time}`}</T>
      </View>
    </Pressable>
  );
});

export function TodoSection({ view, onAll }: { view: MailView; onAll: () => void }) {
  const { c, reduceMotion } = useTheme();
  const q = useList('todos');
  const items = useMemo(() => q.data?.pages.flatMap((p) => p.items), [q.data]);
  const [folded, setFolded] = useState(false);
  const s = todoSection(view, items, q.data?.pages[0]?.total, folded);
  if (!s) return null;
  const open = (t: Thread) => {
    setQueue(s.rows.map((r) => r.id));
    router.push({ pathname: '/thread/[id]', params: { id: t.id, view: 'todos' } });
  };
  return (
    <View testID="todo-section" style={{ marginHorizontal: gutter - 6, marginTop: 14 }}>
      <Card title={s.title} aside={String(s.count)} onPressTitle={() => setFolded((f) => !f)}
        footer={s.more > 0 ? `All ${s.count} to-dos` : undefined} onFooter={onAll}>
        <View style={{ paddingTop: s.rows.length ? 4 : 10, paddingBottom: s.rows.length && !s.more ? 8 : 0 }}>
          {s.rows.map((t) => (
            <Animated.View key={t.id} exiting={rowExit(reduceMotion)} layout={listLayout(reduceMotion)}>
              <SwipeRow item={t} surface={c.card} doneLabel="Complete" onDone={() => done(t, 'todos')}
                onLater={() => later(t)} onDelete={() => trash(t)}>
                <TodoRow thread={t} onOpen={() => open(t)} />
              </SwipeRow>
            </Animated.View>
          ))}
        </View>
      </Card>
    </View>
  );
}

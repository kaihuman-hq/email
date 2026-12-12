// Mail list: the title is a button ("Needs answer ▾") that opens the shelf with counts; the choice is
// remembered. Rows, stack rows (-> /stack), keyset paging, empty state.
import { useState } from 'react';
import { Pressable, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';
import { useLocalSearchParams } from 'expo-router';
import { useEffect } from 'react';
import { useHome } from '../src/data/queries';
import { useLastView } from '../src/data/prefs';
import { useSession } from '../src/data/session';
import { gutter, useTheme } from '../src/theme';
import { Dock, useDockHider } from '../src/ui/Dock';
import { Hairline } from '../src/ui/Hairline';
import { Icon } from '../src/ui/Icon';
import { MailList } from '../src/ui/MailList';
import { Sheet, SheetItem } from '../src/ui/Sheet';
import { T } from '../src/ui/T';
import { SHELF, VIEW_TITLE, isView } from '../src/ui/views';

export default function List() {
  const { c } = useTheme();
  const insets = useSafeAreaInsets();
  const params = useLocalSearchParams<{ view?: string }>();
  const { mode } = useSession();
  const [last, setLast] = useLastView();
  useEffect(() => { if (isView(params.view) && params.view !== last) setLast(params.view); }, [params.view]); // eslint-disable-line react-hooks/exhaustive-deps
  const view = isView(params.view) ? params.view : last;
  const home = useHome().data;
  const [shelf, setShelf] = useState(false);
  const { hidden, onScroll } = useDockHider();
  const counts = home?.counts ?? {};

  const header = (total: number | undefined) => {
    const unread = counts[view]?.unread ?? 0;
    const n = total ?? counts[view]?.total;
    return (
      <View style={{ paddingTop: insets.top + 22, paddingHorizontal: gutter, paddingBottom: 14, gap: 4 }}>
        <Pressable onPress={() => setShelf(true)} accessibilityRole="button" accessibilityLabel={`${VIEW_TITLE[view]}, choose another view`}
          style={({ pressed }) => ({ flexDirection: 'row', alignItems: 'center', gap: 10, alignSelf: 'flex-start', opacity: pressed ? 0.6 : 1 })}>
          <T v="title" style={{ fontSize: 34, lineHeight: 40 }}>{VIEW_TITLE[view]}</T>
          <View style={{ marginTop: 6 }}><Icon name="chevron" color={c.mut} size={16} /></View>
        </Pressable>
        {typeof n === 'number' ? (
          <T v="meta" c="mut">
            {`${n.toLocaleString('en-US')} ${n === 1 ? 'conversation' : 'conversations'}${unread ? ` · ${unread} unread` : ''}`}
          </T>
        ) : null}
      </View>
    );
  };

  return (
    <View style={{ flex: 1, backgroundColor: c.bg }}>
      <MailList key={view} view={view} header={header} onScroll={onScroll} />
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
                  onPress={() => { setLast(v); setShelf(false); }} />
              );
            })}
          </View>
        ))}
      </Sheet>
    </View>
  );
}

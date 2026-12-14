// Mail list: the title is a button ("Needs answer ▾") that opens the shelf with counts; the choice is
// remembered. Rows, stack rows (-> /stack), keyset paging, empty state.
import { useState } from 'react';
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
      <View style={{ paddingTop: insets.top + 26, paddingHorizontal: gutter, paddingBottom: 18, gap: 2 }}>
        <View style={{ position: 'absolute', top: insets.top + 4, right: gutter - 10, zIndex: 2 }}>
          <IconButton icon="gear" label="Settings" color={c.mut} onPress={() => router.push('/settings')} />
        </View>
        <T v="eyebrow" c="mut">Mail</T>
        <Pressable onPress={() => setShelf(true)} accessibilityRole="button" accessibilityLabel={`${VIEW_TITLE[view]}, choose another view`}
          style={({ pressed }) => ({ flexDirection: 'row', alignItems: 'center', gap: 10, alignSelf: 'flex-start', opacity: pressed ? 0.6 : 1 })}>
          <T v="display" style={{ fontSize: 38, lineHeight: 44, letterSpacing: -0.7 }}>{VIEW_TITLE[view]}</T>
          <View style={{ marginTop: 8 }}><Icon name="chevron" color={c.mut} size={15} /></View>
        </Pressable>
        {typeof n === 'number' ? (
          <View style={{ flexDirection: 'row', alignItems: 'center', gap: 8, marginTop: 4 }}>
            <T v="meta" c="mut">{`${n.toLocaleString('en-US')} ${n === 1 ? 'conversation' : 'conversations'}`}</T>
            {unread ? (
              <>
                <View style={{ width: 3, height: 12, borderRadius: 2, backgroundColor: c.mark, marginLeft: 4 }} />
                <T v="meta" c="fg2">{`${unread} unread`}</T>
              </>
            ) : null}
          </View>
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

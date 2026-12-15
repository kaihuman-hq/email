// One project: Mail (flat list) / People (contacts with sent and received counts).
import { useState } from 'react';
import { FlatList, Pressable, RefreshControl, View } from 'react-native';
import { useLocalSearchParams } from 'expo-router';
import { useProjectContacts } from '../src/data/queries';
import { ViewList } from '../src/lists/ViewList';
import { goBack } from '../src/nav/back';
import { gutter, useTheme } from '../src/theme';
import { Bar } from '../src/ui/Bar';
import { ScreenTitle } from '../src/ui/ScreenTitle';
import { Empty } from '../src/ui/Empty';
import { Hairline } from '../src/ui/Hairline';
import { T } from '../src/ui/T';

type Tab = 'mail' | 'people';

function Tabs({ value, onChange }: { value: Tab; onChange: (t: Tab) => void }) {
  const { c, fontScale } = useTheme();
  return (
    <View accessibilityRole="tablist" style={{ flexDirection: 'row', margin: gutter, marginTop: 4, marginBottom: 8, padding: 3, borderRadius: 999, backgroundColor: c.paper2 }}>
      {(['mail', 'people'] as Tab[]).map((t) => {
        const on = t === value;
        const label = t === 'mail' ? 'Mail' : 'People';
        return (
          <Pressable key={t} onPress={() => onChange(t)} accessibilityRole="tab" accessibilityState={{ selected: on }} aria-selected={on} accessibilityLabel={label}
            style={{ flex: 1, minHeight: Math.max(44, 44 * Math.min(fontScale, 1.5)), borderRadius: 999, alignItems: 'center', justifyContent: 'center', backgroundColor: on ? c.card : 'transparent' }}>
            <T v="ui" weight={on ? 'semi' : 'regular'} c={on ? 'fg' : 'mut'}>{label}</T>
          </Pressable>
        );
      })}
    </View>
  );
}

function People({ p, header }: { p: string; header: React.ReactElement }) {
  const { c } = useTheme();
  const q = useProjectContacts(p);
  const items = q.data?.items ?? [];
  return (
    <FlatList
      data={items}
      keyExtractor={(i) => i.addr}
      ListHeaderComponent={header}
      ItemSeparatorComponent={() => <Hairline inset={gutter} right={gutter} />}
      refreshControl={<RefreshControl refreshing={q.isRefetching} onRefresh={() => { void q.refetch(); }} tintColor={c.mut} />}
      ListEmptyComponent={q.isPending ? undefined : <Empty title="No people yet." lines={['People appear once the project has mail.']} />}
      contentContainerStyle={{ paddingBottom: 60 }}
      renderItem={({ item }) => (
        <View accessible accessibilityLabel={`${item.mine ? 'You' : item.name || item.addr}, ${item.addr}. Sent ${item.sent}, received ${item.recv}`}
          style={{ minHeight: 64, paddingHorizontal: gutter, paddingVertical: 12, flexDirection: 'row', alignItems: 'center', gap: 12 }}>
          <View style={{ flex: 1, gap: 2 }}>
            <T v="row1" numberOfLines={1}>{item.mine ? 'You' : item.name || item.addr}</T>
            <T v="meta" c="mut" numberOfLines={1}>{item.addr}</T>
          </View>
          <T v="time" c="mut">{`${item.sent} sent · ${item.recv} received`}</T>
        </View>
      )}
    />
  );
}

export default function Project() {
  const { c } = useTheme();
  const { p = '' } = useLocalSearchParams<{ p?: string }>();
  const [tab, setTab] = useState<Tab>('mail');
  const header = <><ScreenTitle title={p} eyebrow="Project" /><Tabs value={tab} onChange={setTab} /></>;
  return (
    <View style={{ flex: 1, backgroundColor: c.bg }}>
      <Bar onBack={() => goBack('/projects')} />
      {tab === 'mail' ? <ViewList key={p} view="project" p={p}
        header={(sel) => <>{sel ? <View style={{ alignItems: 'flex-end', paddingHorizontal: 8 }}>{sel}</View> : null}{header}</>} /> : <People p={p} header={header} />}
    </View>
  );
}

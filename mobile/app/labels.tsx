// Labels from the server config: hue dot, counts; tap opens the label's list.
import { FlatList, Pressable, RefreshControl, View } from 'react-native';
import { router } from 'expo-router';
import { useConfig } from '../src/data/queries-triage';
import { goBack } from '../src/nav/back';
import { gutter, useTheme } from '../src/theme';
import { Bar } from '../src/ui/Bar';
import { ScreenTitle } from '../src/ui/ScreenTitle';
import { Empty } from '../src/ui/Empty';
import { Hairline } from '../src/ui/Hairline';
import { T } from '../src/ui/T';

export default function Labels() {
  const { c } = useTheme();
  const q = useConfig();
  const labels = q.data?.labels ?? [];
  return (
    <View style={{ flex: 1, backgroundColor: c.bg }}>
      <Bar onBack={() => goBack('/today')} />
      <FlatList
        data={labels}
        ListHeaderComponent={<ScreenTitle title="Labels" />}
        keyExtractor={(l) => l.name}
        ItemSeparatorComponent={() => <Hairline inset={gutter + 26} right={gutter} />}
        refreshControl={<RefreshControl refreshing={q.isRefetching} onRefresh={() => { void q.refetch(); }} tintColor={c.mut} />}
        ListEmptyComponent={q.isPending ? undefined : q.isError
          ? <Empty title="Labels appear here once your server shares them." />
          : <Empty title="No labels yet." />}
        contentContainerStyle={{ paddingBottom: 60 }}
        renderItem={({ item: l }) => (
          <Pressable onPress={() => router.push({ pathname: '/list', params: { view: 'label', l: l.name } } as never)}
            accessibilityRole="button" accessibilityLabel={`${l.name}. ${l.n} conversations, ${l.unread} unread`}
            style={({ pressed }) => ({ minHeight: 56, flexDirection: 'row', alignItems: 'center', gap: 14, paddingHorizontal: gutter,
              paddingVertical: 10, backgroundColor: pressed ? c.paper2 : 'transparent' })}>
            <View style={{ width: 12, height: 12, borderRadius: 6, backgroundColor: `hsl(${Math.round(l.hue) % 360}, 52%, 52%)` }} />
            <T v="row1" numberOfLines={1} style={{ flex: 1 }}>{l.name}</T>
            <T v="time" c="mut">{l.unread ? `${l.unread} new · ${l.n}` : String(l.n)}</T>
          </Pressable>
        )}
      />
    </View>
  );
}

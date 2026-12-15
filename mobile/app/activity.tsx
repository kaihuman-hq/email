// Activity: range chips, report cards, arrivals, the heat map and the rules that ran.
import { useState } from 'react';
import { Pressable, RefreshControl, ScrollView, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';
import type { ActivityRange } from '../src/api/types-manage';
import { Arrivals } from '../src/activity/Arrivals';
import { Heat } from '../src/activity/Heat';
import { Report } from '../src/activity/Report';
import { useActivity } from '../src/data/queries';
import { goBack } from '../src/nav/back';
import { rowTime } from '../src/time-core';
import { gutter, useTheme } from '../src/theme';
import { Bar } from '../src/ui/Bar';
import { ScreenTitle } from '../src/ui/ScreenTitle';
import { Card } from '../src/ui/Card';
import { Empty } from '../src/ui/Empty';
import { Hairline } from '../src/ui/Hairline';
import { T } from '../src/ui/T';
import { tzo, useNow } from '../src/ui/clock';

const RANGES: { id: ActivityRange; label: string }[] = [
  { id: '24h', label: '24 h' }, { id: '7d', label: '7 days' }, { id: '4w', label: '4 weeks' },
];

function Chips({ value, onChange }: { value: ActivityRange; onChange: (r: ActivityRange) => void }) {
  const { c, fontScale } = useTheme();
  return (
    <View accessibilityRole="tablist" style={{ flexDirection: 'row', marginHorizontal: gutter, padding: 3, borderRadius: 999, backgroundColor: c.paper2 }}>
      {RANGES.map((r) => {
        const on = r.id === value;
        return (
          <Pressable key={r.id} onPress={() => onChange(r.id)} accessibilityRole="tab" accessibilityState={{ selected: on }} aria-selected={on}
            accessibilityLabel={r.label} style={{ flex: 1, minHeight: Math.max(44, 44 * Math.min(fontScale, 1.5)), borderRadius: 999,
              alignItems: 'center', justifyContent: 'center', backgroundColor: on ? c.card : 'transparent' }}>
            <T v="ui" weight={on ? 'semi' : 'regular'} c={on ? 'fg' : 'mut'}>{r.label}</T>
          </Pressable>
        );
      })}
    </View>
  );
}

export default function Activity() {
  const { c } = useTheme();
  const insets = useSafeAreaInsets();
  const [range, setRange] = useState<ActivityRange>('7d');
  const q = useActivity(range);
  const now = useNow();
  const a = q.data;
  return (
    <View style={{ flex: 1, backgroundColor: c.bg }}>
      <Bar onBack={() => goBack('/today')} />
      <ScrollView contentContainerStyle={{ paddingBottom: insets.bottom + 40, gap: 18 }}
        refreshControl={<RefreshControl refreshing={q.isRefetching} onRefresh={() => { void q.refetch(); }} tintColor={c.mut} />}>
        <View style={{ marginBottom: -18 }}><ScreenTitle title="Activity" /></View>
        <Chips value={range} onChange={setRange} />
        {q.isError && !a ? <Empty title="Activity is out of reach." lines={['Pull to try again.']} action="Try again" onAction={() => q.refetch()} /> : null}
        {a ? (
          <>
            <View style={{ paddingHorizontal: 14, gap: 18 }}>
              <Report title="Yesterday" r={a.report.yesterday} />
              <Report title="Last 7 days" r={a.report.week} />
              <Arrivals points={a.arrivals} range={range} />
            </View>
            <Heat firstDay={a.heat.first_day} days={a.heat.days} levels={a.heat.levels} />
            <View style={{ paddingHorizontal: 14 }}>
              <Card title="Rules at work" aside={String(a.rules.length)}>
                {a.rules.length === 0 ? (
                  <T v="meta" c="mut" style={{ padding: gutter - 4, paddingTop: 8 }}>No rule has run yet.</T>
                ) : a.rules.map((r, i) => (
                  <View key={r.rule_id}>
                    {i ? <Hairline inset={gutter - 4} /> : null}
                    <View accessible accessibilityLabel={`${r.name}, ${r.total} runs, last ${rowTime(r.last_at, now, tzo())}. ${r.actions.join(', ')}`}
                      style={{ paddingHorizontal: gutter - 4, paddingVertical: 12, gap: 2 }}>
                      <View style={{ flexDirection: 'row', gap: 10 }}>
                        <T v="row1" numberOfLines={1} style={{ flex: 1 }}>{r.name}</T>
                        <T v="time" c="mut">{`${r.total}×`}</T>
                      </View>
                      <T v="small" c="mut" numberOfLines={2}>{`${r.actions.join(' · ')} · last ${rowTime(r.last_at, now, tzo())}`}</T>
                    </View>
                  </View>
                ))}
              </Card>
            </View>
          </>
        ) : null}
      </ScrollView>
    </View>
  );
}

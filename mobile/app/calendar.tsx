// Calendar: the next 14 days, grouped by local day.
import { useMemo } from 'react';
import { RefreshControl, SectionList, View } from 'react-native';
import type { AgendaItem2 } from '../src/api/types-triage';
import { groupByDay } from '../src/calendar/agenda-core';
import { useAgenda } from '../src/data/queries';
import { gutter, useTheme } from '../src/theme';
import { Dock, useDockInset } from '../src/ui/Dock';
import { StatusScrim, TopActions } from '../src/ui/TopActions';
import { ScreenTitle } from '../src/ui/ScreenTitle';
import { Empty } from '../src/ui/Empty';
import { T } from '../src/ui/T';
import { useNow } from '../src/ui/clock';

const hm = (t: number) => new Date(t * 1000).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit', hour12: false });
const when = (e: AgendaItem2) => (e.all_day ? 'All day' : `${hm(e.start)}–${hm(e.end)}`);
const ANSWER: Record<string, string> = { yes: 'Going', maybe: 'Maybe', no: 'Declined' };

export default function Calendar() {
  const { c } = useTheme();
  const q = useAgenda(14);
  const inset = useDockInset();
  const now = useNow();
  const groups = useMemo(
    () => groupByDay(q.data?.items ?? [], new Date().getTimezoneOffset(), now, 14, (t) => new Date(t * 1000).getTimezoneOffset()),
    [q.data, now],
  );
  return (
    <View style={{ flex: 1, backgroundColor: c.bg }}>
      <SectionList
        sections={groups.map((g) => ({ title: g.label, data: g.items }))}
        keyExtractor={(e, i) => `${e.id}:${i}`}
        stickySectionHeadersEnabled={false}
        ListHeaderComponent={<><TopActions /><ScreenTitle title="Calendar" sub="The next two weeks" /></>}
        refreshControl={<RefreshControl refreshing={q.isRefetching} onRefresh={() => { void q.refetch(); }} tintColor={c.mut} />}
        ListEmptyComponent={q.isPending ? undefined : q.isError
          ? <Empty title="The calendar is out of reach." lines={['Pull to try again.']} action="Try again" onAction={() => q.refetch()} />
          : <Empty title="Nothing in the next two weeks." lines={['A free calendar.']} />}
        contentContainerStyle={{ paddingBottom: inset }}
        renderSectionHeader={({ section }) => (
          <View style={{ paddingHorizontal: gutter, paddingTop: 22, paddingBottom: 6 }}>
            <T v="eyebrow" c="mut" accessibilityRole="header">{section.title}</T>
          </View>
        )}
        renderItem={({ item: e }) => (
          <View accessible accessibilityLabel={`${when(e)}. ${e.title}${e.where ? `. ${e.where}` : ''}${e.answer ? `. ${ANSWER[e.answer] ?? e.answer}` : ''}`}
            style={{ minHeight: 60, paddingHorizontal: gutter, paddingVertical: 10, flexDirection: 'row', gap: 14, alignItems: 'flex-start' }}>
            <T v="time" weight="semi" c={e.all_day ? 'mut' : 'fg'} style={{ width: 92 }}>{when(e)}</T>
            <View style={{ flex: 1, gap: 2 }}>
              <T v="row1">{e.title}</T>
              {e.where ? <T v="small" c="mut" numberOfLines={2}>{e.where}</T> : null}
            </View>
            {e.answer ? (
              <View style={{ paddingHorizontal: 8, paddingVertical: 2, borderRadius: 8, backgroundColor: c.paper2 }}>
                <T v="small" weight="medium" c="fg2">{ANSWER[e.answer] ?? e.answer}</T>
              </View>
            ) : null}
          </View>
        )}
      />
      <StatusScrim />
      <Dock active="calendar" />
    </View>
  );
}

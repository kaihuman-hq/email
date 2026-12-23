// Today: the serif date, one calm count line, the Clear ring, then cards in a fixed order
// (Screener, Agenda, Needs you, To do, Due today, No answer yet, Problems), absent when empty.
import { useCallback, useState } from 'react';
import { Pressable, RefreshControl, View } from 'react-native';
import Animated from 'react-native-reanimated';
import { router } from 'expo-router';
import type { AgendaEvent, Home, Item, Section, SectionKey, View as MailView } from '../src/api/types';
import { invalidate, useHome, useSweep, useSyncProblems } from '../src/data/queries';
import { todayLine } from '../src/sweep/sweep-core';
import type { Sweep } from '../src/api/types';
import { useApi } from '../src/api/client';
import { haptics } from '../src/actions/haptics';
import { showPill } from '../src/actions/pill';
import { ERROR_MS } from '../src/actions/pill-core';
import { problemLine } from '../src/outbox/outbox-core';
import { Button } from '../src/ui/Button';
import { agendaTime, countLine, greeting, headline, summaryLine } from '../src/time-core';
import { enter, gutter, listLayout, rowExit, useTheme } from '../src/theme';
import { Card } from '../src/ui/Card';
import { Dock, useDockHider, useDockInset } from '../src/ui/Dock';
import { Empty } from '../src/ui/Empty';
import { Hairline } from '../src/ui/Hairline';
import { Icon } from '../src/ui/Icon';
import { Ring } from '../src/ui/Ring';
import { ROW_TEXT_INSET, Row } from '../src/ui/Row';
import { StackRow } from '../src/ui/StackRow';
import { T } from '../src/ui/T';
import { Tile } from '../src/ui/Tile';
import { StatusScrim, TopActions } from '../src/ui/TopActions';
import { done, later, trash } from '../src/ui/acts';
import { tzo, useNow } from '../src/ui/clock';
import { setQueue } from '../src/ui/queue';
import { SwipeRow } from '../src/gestures/SwipeRow';

const ORDER: SectionKey[] = ['needs-you', 'todo', 'due', 'stale', 'problems'];
const SECTION_VIEW: Partial<Record<SectionKey, MailView>> = {
  'needs-you': 'needs-answer', todo: 'todos', due: 'snoozed', stale: 'waiting',
};
const CARD_PAD = 18;

function openItem(item: Item, view: MailView | undefined, all: Item[]) {
  if (item.t === 'stack') {
    router.push({ pathname: '/stack', params: { key: item.key, view: view ?? item.newest.container, title: item.title } });
    return;
  }
  setQueue(all.filter((i) => i.t === 'thread').map((i) => (i as { id: string }).id));
  router.push({ pathname: '/thread/[id]', params: { id: item.id, view: view ?? item.container } });
}

function Header({ home }: { home: Home }) {
  const { c, t, fontScale } = useTheme();
  const now = useNow();
  const h = headline(now, tzo());
  const syncing = !home.sync.backfill_done;
  const share = home.handled_today + home.open > 0 ? home.handled_today / (home.handled_today + home.open) : 1;
  const ring = 64 * Math.min(Math.max(fontScale, 1), 1.3);
  return (
    <View style={{ paddingHorizontal: gutter + 2, paddingTop: 8, paddingBottom: 28 }}>
      <View style={{ flexDirection: 'row', alignItems: 'flex-end', gap: 16 }}>
        <View style={{ flex: 1, gap: 4 }}>
          <T v="eyebrow" c="mut">{`${h.month} · ${greeting(now, tzo())}`}</T>
          <T v="display" accessibilityRole="header">{`${h.weekday} ${h.day}`}</T>
        </View>
        {!syncing && home.open > 0 ? (
          <Pressable onPress={() => router.push('/clear')} accessibilityRole="button"
            accessibilityLabel={`Clear, ${Math.round(share * 100)} percent of today handled`}
            style={({ pressed }) => ({ opacity: pressed ? 0.7 : 1, transform: [{ scale: pressed ? 0.97 : 1 }], marginBottom: 4 })}>
            <Ring size={ring} stroke={1.5} progress={share} color={c.acc} track={c.line2}>
              <T v="meta" weight="semi" c="fg" style={{ fontSize: t.meta.fontSize }}>Clear</T>
            </Ring>
          </Pressable>
        ) : null}
      </View>
      <View style={{ width: 36, height: 1.5, backgroundColor: c.fg, opacity: 0.85, marginTop: 16, marginBottom: 14 }} />
      {syncing ? (
        <T v="lede" c="fg2">{`Getting your mail · ${home.sync.stored.toLocaleString('en-US')} so far`}</T>
      ) : (
        <T v="lede" c="fg2" accessibilityLabel={`${summaryLine(home.open, home.needs_you, home.handled_today)} ${countLine(home.open, home.needs_you)}`}>
          {summaryLine(home.open, home.needs_you, home.handled_today)}
        </T>
      )}
    </View>
  );
}

function ScreenerCard({ home }: { home: Home }) {
  const { c } = useTheme();
  const n = home.screener.senders;
  return (
    <Pressable onPress={() => router.push('/screener')} accessibilityRole="button"
      accessibilityLabel={`${n} new ${n === 1 ? 'sender' : 'senders'}, open the Screener`}>
      {({ pressed }) => (
        <Card style={{ opacity: pressed ? 0.8 : 1 }}>
          <View style={{ flexDirection: 'row', alignItems: 'center', padding: CARD_PAD, gap: 16 }}>
            <View style={{ flexDirection: 'row' }}>
              {home.screener.tiles.slice(0, 5).map((tile, i) => (
                <View key={i} style={{ marginLeft: i ? -10 : 0, borderRadius: 40, borderWidth: 2, borderColor: c.card, zIndex: 5 - i }}>
                  <Tile tile={tile} size={34} />
                </View>
              ))}
            </View>
            <View style={{ flex: 1, gap: 2 }}>
              <T v="headline">{`${n} new ${n === 1 ? 'sender' : 'senders'}`}</T>
              <T v="meta" c="mut">Let them in, or keep them out</T>
            </View>
            <View style={{ transform: [{ rotate: '-90deg' }] }}><Icon name="chevron" color={c.mut} size={14} /></View>
          </View>
        </Card>
      )}
    </Pressable>
  );
}

/** Sweep (zero plan F1): the open mail as a few batches, one swipe each. */
function SweepCard({ sweep }: { sweep: Sweep }) {
  const { c } = useTheme();
  const line = todayLine(sweep.batches.length, sweep.est_seconds);
  return (
    <Pressable testID="today-sweep" onPress={() => router.push('/sweep' as never)} accessibilityRole="button"
      accessibilityLabel={`Sweep, ${line}`}>
      {({ pressed }) => (
        <Card style={{ opacity: pressed ? 0.8 : 1 }}>
          <View style={{ flexDirection: 'row', alignItems: 'center', padding: CARD_PAD, gap: 16 }}>
            <View style={{ width: 34, height: 34, borderRadius: 17, backgroundColor: c.paper2, alignItems: 'center', justifyContent: 'center' }}>
              <Icon name="check" color={c.fg} size={16} />
            </View>
            <View style={{ flex: 1, gap: 2 }}>
              <T v="headline">{`Sweep · ${line}`}</T>
              <T v="meta" c="mut">{`${sweep.total} mails in batches, one swipe each`}</T>
            </View>
            <View style={{ transform: [{ rotate: '-90deg' }] }}><Icon name="chevron" color={c.mut} size={14} /></View>
          </View>
        </Card>
      )}
    </Pressable>
  );
}

function AgendaCard({ events }: { events: AgendaEvent[] }) {
  const { c } = useTheme();
  const now = useNow();
  const off = tzo();
  const next = [...events].sort((a, b) => Number(b.all_day) - Number(a.all_day) || a.start - b.start).slice(0, 3);
  return (
    <Card title="Agenda" onPressTitle={() => router.push('/calendar' as never)}>
      <View style={{ flexDirection: 'row', paddingHorizontal: CARD_PAD - 4, paddingTop: 6, paddingBottom: CARD_PAD }}>
        {next.map((ev, i) => (
          <View key={i} style={{ flex: 1, paddingHorizontal: 4, borderLeftWidth: i ? 1 : 0, borderLeftColor: c.line, paddingLeft: i ? 12 : 4, gap: 3 }}>
            <T v="time" weight="semi" c={ev.all_day ? 'mut' : 'fg'} numberOfLines={1}>{agendaTime(ev, now, off)}</T>
            <T v="row2" numberOfLines={3}>{ev.title}</T>
            {ev.where ? <T v="small" c="mut" numberOfLines={1}>{ev.where}</T> : null}
          </View>
        ))}
      </View>
    </Card>
  );
}

function SectionCard({ s }: { s: Section }) {
  const { c, reduceMotion } = useTheme();
  const view = SECTION_VIEW[s.key];
  const more = s.total > s.items.length && view;
  return (
    <Card title={s.title} aside={String(s.total)} footer={more ? `All ${s.total}` : undefined}
      onFooter={view ? () => router.push({ pathname: '/list', params: { view } }) : undefined}>
      <View style={{ paddingBottom: more ? 0 : 6 }}>
        {s.items.slice(0, 4).map((item, i) => (
          <Animated.View key={item.t === 'stack' ? item.key : item.id} exiting={rowExit(reduceMotion)} layout={listLayout(reduceMotion)}>
            {i ? <Hairline inset={ROW_TEXT_INSET - gutter + CARD_PAD} /> : null}
            <SwipeRow item={item} onDone={() => done(item, view ?? (item.t === 'stack' ? item.newest.container : item.container))} onLater={() => later(item)} onDelete={() => trash(item)}>
              {item.t === 'stack'
                ? <StackRow stack={item} pad={CARD_PAD} flat surface={c.card} onPress={() => openItem(item, view, s.items)} />
                : <Row thread={item} pad={CARD_PAD} surface={c.card} note={s.notes?.[item.id]} onPress={() => openItem(item, view, s.items)} />}
            </SwipeRow>
          </Animated.View>
        ))}
      </View>
    </Card>
  );
}

function ProblemsCard({ s }: { s: Section }) {
  const api = useApi();
  const q = useSyncProblems();
  const [busy, setBusy] = useState<string | null>(null);
  const items = q.data?.items ?? [];
  // Split the count only once the list is in (else every problem reads as a failed send).
  const sends = q.isPending ? 0 : Math.max(0, s.total - items.length);
  const act = async (id: string, f: () => Promise<void>, text: string) => {
    setBusy(id);
    try { await f(); haptics.success(); showPill({ kind: 'info', text }); } catch {
      haptics.warning(); showPill({ kind: 'error', text: 'Could not reach the server', ms: ERROR_MS });
    }
    setBusy(null);
    invalidate('sync-problems', 'home');
  };
  return (
    <Card title="Problems" aside={String(s.total)} footer="Open outbox" onFooter={() => router.push('/outbox' as never)}>
      <View style={{ paddingHorizontal: gutter - 4, paddingTop: 6, paddingBottom: 14, gap: 12 }}>
        {sends > 0 ? <T v="row2" c="fg2">{sends === 1 ? '1 message was not sent' : `${sends} messages were not sent`}</T> : null}
        {items.map((p) => (
          <View key={p.id} style={{ gap: 6 }} accessible={false}>
            <T v="row2" numberOfLines={2}>{problemLine(p)}</T>
            {p.error ? <T v="meta" c="mut" numberOfLines={2}>{`Gmail refused: ${p.error}`}</T> : null}
            <View style={{ flexDirection: 'row', gap: 8 }}>
              <Button label="Retry" kind="ink" disabled={busy === p.id} style={{ flex: 1 }}
                accessibilityLabel={`Retry: ${problemLine(p)}`}
                onPress={() => void act(p.id, () => api.syncProblem.retry(p.id), 'Will try again')} />
              <Button label="Drop" kind="danger" disabled={busy === p.id} style={{ flex: 1 }}
                accessibilityLabel={`Drop: ${problemLine(p)}`}
                onPress={() => void act(p.id, () => api.syncProblem.drop(p.id), 'Change dropped')} />
            </View>
          </View>
        ))}
        {!sends && !items.length ? <T v="row2" c="fg2">{`${s.total} need a look`}</T> : null}
      </View>
    </Card>
  );
}

function Calm({ home }: { home: Home }) {
  const now = useNow();
  const lines: string[] = [];
  if (home.zero.streak > 0) lines.push(`Day ${home.zero.streak} at zero`);
  if (home.next_wake) lines.push(`Snoozed mail returns ${agendaTime({ start: home.next_wake, all_day: false }, now, tzo())}`);
  return <Empty title="Nothing needs you." lines={lines} />;
}

export default function Today() {
  const { c, reduceMotion } = useTheme();
  const q = useHome();
  const sweep = useSweep();
  const { hidden, onScroll } = useDockHider();
  const space = useDockInset();
  const [pulling, setPulling] = useState(false);
  const refresh = useCallback(async () => {
    setPulling(true);
    try { await Promise.all([q.refetch(), sweep.refetch()]); } finally { setPulling(false); }
  }, [q, sweep]);

  const home = q.data;
  const sections = home
    ? ORDER.map((k) => home.sections.find((s) => s.key === k)).filter((s): s is Section => !!s && (s.items.length > 0 || (s.key === 'problems' && s.total > 0)))
    : [];
  const blocks: { key: string; node: React.ReactNode }[] = [];
  if (home) {
    if (sweep.data && sweep.data.batches.length > 0) blocks.push({ key: 'sweep', node: <SweepCard sweep={sweep.data} /> });
    if (home.screener.senders > 0) blocks.push({ key: 'screener', node: <ScreenerCard home={home} /> });
    if (home.agenda.length > 0) blocks.push({ key: 'agenda', node: <AgendaCard events={home.agenda} /> });
    for (const s of sections) blocks.push({ key: s.key, node: s.key === 'problems' ? <ProblemsCard s={s} /> : <SectionCard s={s} /> });
  }
  const calm = home && home.sync.backfill_done && blocks.length === 0;

  return (
    <View style={{ flex: 1, backgroundColor: c.bg }}>
      <Animated.ScrollView
        onScroll={onScroll}
        scrollEventThrottle={16}
        contentContainerStyle={{ paddingBottom: space }}
        refreshControl={<RefreshControl refreshing={pulling} onRefresh={refresh} tintColor={c.mut} />}>
        {/* More (Settings inside) and the Demo chip, also while home loads or fails; scrolls away. */}
        <TopActions />
        {home ? <Header home={home} /> : <View style={{ height: 180 }} />}
        {q.isError && !home ? (
          <Empty title="Mail is out of reach." lines={['Check the connection, then pull to try again.']} action="Try again" onAction={refresh} />
        ) : null}
        {calm ? <Calm home={home} /> : null}
        <View style={{ paddingHorizontal: 14, gap: 18 }}>
          {blocks.map((b, i) => (
            <Animated.View key={b.key} entering={enter(reduceMotion, i)} exiting={rowExit(reduceMotion)} layout={listLayout(reduceMotion)}>
              {b.node}
            </Animated.View>
          ))}
        </View>
      </Animated.ScrollView>
      <StatusScrim />
      <Dock active="today" hidden={hidden} />
    </View>
  );
}

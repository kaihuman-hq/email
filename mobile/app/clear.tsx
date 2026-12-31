// Clear (R2 3.8): one queue (Screener senders as deck cards, then needs-you, then Needs answer).
// A reading desk: header ring + "5 left" + close, a progress rail across the top; each thread is a
// sheet of paper on the desk with the next ones peeking at its right edge and an "Up next" line
// under it. Swipe right Done / left Later, footer Done · Later · Reply. The next sheet slides in
// from the right. Ends on Zero (once a day) or a pill.
import { useCallback, useEffect, useRef, useState, type ReactNode } from 'react';
import { useColorScheme } from 'react-native';
import { Pressable, StyleSheet, Text, View } from 'react-native';
import { router } from 'expo-router';
import { goBack } from '../src/nav/back';
import Animated, { useAnimatedStyle, useSharedValue, withSpring, withTiming } from 'react-native-reanimated';
import { useSafeAreaInsets } from 'react-native-safe-area-context';
import type { Op, Thread } from '../src/api/types';
import { useApi } from '../src/api/client';
import { usePalette } from '../src/actions/palette';
import { showPill } from '../src/actions/pill';
import { INFO_MS } from '../src/actions/pill-core.ts';
import { runOps } from '../src/actions/run';
import { buildQueue, ending, leftLabel, shown, type Entry } from '../src/clear/queue-core.ts';
import { Reader } from '../src/clear/Reader';
import { zeroShownToday } from '../src/clear/zero-day';
import { DeckCard, type DeckHandle } from '../src/gestures/DeckCard';
import { DeckActions, decisionOp, type Decision } from '../src/gestures/DeckActions';
import { Close } from '../src/gestures/Glyphs';
import { Ring } from '../src/gestures/Ring';
import { SwipeRow } from '../src/gestures/SwipeRow';
import { fade, settle, useReducedMotion } from '../src/gestures/motion';
import { Later } from '../src/sheets/Later';
import { brand } from '../src/theme';
import { font } from '../src/theme/tokens';
import { localDay } from '../src/when-core.ts';

export default function ClearScreen() {
  const api = useApi();
  const pal = usePalette();
  const insets = useSafeAreaInsets();
  const [queue, setQueue] = useState<Entry[] | null>(null);
  const [failed, setFailed] = useState(false);
  const [pos, setPos] = useState(0);
  const [later, setLater] = useState(false);
  const homeOpen = useRef(0);
  const lastOpen = useRef<number | null>(null);
  const pending = useRef<Promise<unknown>>(Promise.resolve());
  const card = useRef<DeckHandle>(null);
  const ring = useSharedValue(0);
  const endedRef = useRef(false);
  const mounted = useRef(true);
  useEffect(() => { mounted.current = true; return () => { mounted.current = false; }; }, []);

  const load = useCallback(() => {
    setFailed(false);
    const tzo = new Date().getTimezoneOffset();
    Promise.all([api.screener(), api.home(tzo), api.list('needs-answer')]).then(([sc, home, na]) => {
      homeOpen.current = home.open;
      setQueue(buildQueue(sc.senders, home, na.items));
    }, () => setFailed(true));
  }, [api]);
  useEffect(load, [load]);

  const total = queue?.length ?? 0;
  const left = Math.max(0, total - pos);
  useEffect(() => { ring.value = withTiming(shown(pos, left), { duration: 420 }); }, [pos, left, ring]);
  const rail = useAnimatedStyle(() => ({ width: `${Math.round(ring.value * 1000) / 10}%` }));

  const end = useCallback(async () => {
    if (endedRef.current) return;
    endedRef.current = true;
    await pending.current;
    if (!mounted.current) return; // closed while the last action ran: no navigation from a gone screen
    const open = lastOpen.current ?? homeOpen.current;
    if (ending(0, open, zeroShownToday(localDay(new Date()))) === 'zero') { router.replace('/zero'); return; }
    showPill({ kind: 'info', text: 'All clear', ms: INFO_MS });
    goBack();
  }, []);

  useEffect(() => { if (queue && pos >= queue.length) void end(); }, [queue, pos, end]);

  const entry = queue?.[pos];

  // One action per entry (a double tap must not act on the next one).
  const acted = useRef<string | null>(null);
  const act = (ops: Op[], label: string, hide?: string[]) => {
    if (!entry || acted.current === entry.key) return;
    acted.current = entry.key;
    // Chained: each run starts after the one before, so `lastOpen` is the count after the newest op.
    pending.current = pending.current
      .then(() => runOps(ops, label, hide ? { hide } : {}))
      .then((o) => { lastOpen.current = o.open; }, () => {});
    setLater(false);
    setPos((p) => p + 1);
  };

  const decide = (d: Decision) => {
    if (entry?.kind !== 'sender') return;
    const { label, op } = decisionOp(d, entry.sender.addr);
    act([op], label, entry.sender.thread_ids);
  };
  const pressDecide = (d: Decision) => { card.current?.fling(d === 'block' ? 'left' : 'right', () => decide(d)); };

  const thread: Thread | null = entry?.kind === 'thread' ? entry.thread : null;
  const ids = thread ? [thread.id] : [];
  const done = () => act([{ op: 'done', ids }], 'Done');

  return (
    <View style={[s.screen, { backgroundColor: pal.bg, paddingTop: insets.top + 4 }]}>
      <View style={s.head}>
        <View style={s.ringBox}><Ring value={ring} size={22} stroke={2.5} color={pal.acc} track={pal.line} /></View>
        <Text style={[s.left, { color: pal.fg2 }]} accessibilityLiveRegion="polite">{queue ? leftLabel(left) : ''}</Text>
        <Pressable onPress={() => goBack()} accessibilityRole="button" accessibilityLabel="Close" hitSlop={12} style={s.close}>
          <Close color={pal.fg} />
        </Pressable>
      </View>
      <View style={[s.track, { backgroundColor: pal.line }]} accessibilityElementsHidden importantForAccessibility="no-hide-descendants">
        <Animated.View style={[s.fill, { backgroundColor: pal.acc }, rail]} />
      </View>

      <View style={s.body}>
        {failed ? (
          <Pressable onPress={load} style={s.center} accessibilityRole="button" accessibilityLabel="Retry">
            <Text style={[s.note, { color: pal.mut }]}>Couldn't load. <Text style={{ color: pal.accText }}>Retry</Text></Text>
          </Pressable>
        ) : !entry ? (
          <View style={s.center}><Text style={[s.note, { color: pal.mut }]}>{queue ? '' : 'Loading…'}</Text></View>
        ) : (
          <SlideIn key={entry.key}>
            {entry.kind === 'sender' ? (
              <View style={s.deck}>
                <DeckCard ref={card} sender={entry.sender} depth={0} active onAllow={() => decide('allow')} onBlock={() => decide('block')} />
              </View>
            ) : (
              <Desk behind={Math.min(2, total - pos - 1)}>
                <SwipeRow item={entry.thread} pane surface={pal.card} radius={SHEET_R} parked={later} onDone={done} onLater={() => setLater(true)}>
                  <Reader thread={entry.thread} />
                </SwipeRow>
              </Desk>
            )}
            <UpNext entry={queue?.[pos + 1]} />
          </SlideIn>
        )}
      </View>

      <View style={[s.foot, { paddingBottom: insets.bottom + 12, borderTopColor: pal.line }]}>
        {entry?.kind === 'sender' ? (
          <DeckActions onDecide={pressDecide} />
        ) : (
          <View style={s.targets}>
            <Target label="Done" primary onPress={done} disabled={!thread} />
            <Target label="Later" onPress={() => setLater(true)} disabled={!thread} />
            <Target label="Reply" onPress={() => thread && router.push(`/compose?thread=${thread.id}&mode=reply`)} disabled={!thread} />
          </View>
        )}
      </View>

      <Later
        open={later}
        onClose={() => setLater(false)}
        onPick={(until) => act([{ op: 'snooze', ids, until }], 'Snoozed')}
        onTodo={() => act([{ op: 'todo', ids, on: true, prev: thread?.container }], 'To do')}
        onAside={() => act([{ op: 'aside', ids, on: true }], 'Set aside')}
      />
    </View>
  );
}

const SHEET_R = 22;

/** The desk: one sheet of paper, the next ones peeking at its right edge (they slide in from there). */
function Desk({ behind, children }: { behind: number; children: ReactNode }) {
  const pal = usePalette();
  const dark = useColorScheme() === 'dark';
  const edge = dark ? pal.line2 : pal.edge;
  return (
    <View style={s.desk}>
      {behind >= 2 ? <View style={[s.under2, { backgroundColor: pal.card, borderColor: edge }]} /> : null}
      {behind >= 1 ? <View style={[s.under1, { backgroundColor: pal.card, borderColor: edge }]} /> : null}
      <View style={[s.sheet, { backgroundColor: pal.card, borderColor: edge, boxShadow: dark
        ? '0px 24px 44px -24px rgba(0,0,0,0.9)'
        : '0px 1px 2px rgba(22,24,29,0.05), 0px 22px 40px -26px rgba(22,24,29,0.3)' }]}>
        {children}
      </View>
    </View>
  );
}

/** One quiet line under the sheet: what comes after this one. */
function UpNext({ entry }: { entry?: Entry }) {
  const pal = usePalette();
  if (!entry) return <View style={s.next} />;
  const text = entry.kind === 'sender'
    ? `New sender · ${entry.sender.name || entry.sender.addr}`
    : `${entry.thread.from.mine ? 'You' : entry.thread.from.name || entry.thread.from.addr} · ${entry.thread.subject || '(no subject)'}`;
  return (
    <View style={s.next}>
      <Text style={[s.nextText, { color: pal.mut }]} numberOfLines={1}>
        <Text style={{ fontFamily: font.sansMedium, color: pal.fg2 }}>Up next  </Text>{text}
      </Text>
    </View>
  );
}

function SlideIn({ children }: { children: ReactNode }) {
  const reduce = useReducedMotion();
  const x = useSharedValue(reduce ? 0 : 56);
  const o = useSharedValue(0);
  useEffect(() => {
    if (!reduce) x.value = withSpring(0, settle);
    o.value = withTiming(1, fade);
  }, [reduce, x, o]);
  const st = useAnimatedStyle(() => ({ opacity: o.value, transform: [{ translateX: x.value }] }));
  return <Animated.View style={[s.flex, st]}>{children}</Animated.View>;
}

function Target({ label, onPress, primary, disabled }: { label: string; onPress: () => void; primary?: boolean; disabled?: boolean }) {
  const pal = usePalette();
  return (
    <Pressable
      onPress={onPress}
      disabled={disabled}
      accessibilityRole="button"
      accessibilityLabel={label}
      style={({ pressed }) => [
        s.target,
        primary ? { backgroundColor: brand.lime } : { borderColor: pal.line2, borderWidth: 1 },
        { opacity: disabled ? 0.4 : pressed ? 0.7 : 1 },
      ]}
    >
      <Text style={[s.targetText, { color: primary ? brand.ink : pal.fg }]}>{label}</Text>
    </Pressable>
  );
}

const s = StyleSheet.create({
  screen: { flex: 1 },
  flex: { flex: 1 },
  head: { flexDirection: 'row', alignItems: 'center', paddingHorizontal: 16, minHeight: 44, gap: 10 },
  ringBox: { width: 26, alignItems: 'center' },
  track: { height: 2, marginHorizontal: 18, marginTop: 4, borderRadius: 1, overflow: 'hidden' },
  fill: { height: 2, borderRadius: 1 },
  desk: { flex: 1, marginTop: 14, marginLeft: 14, marginRight: 26 },
  sheet: { flex: 1, borderRadius: SHEET_R, borderWidth: StyleSheet.hairlineWidth * 2 },
  under1: { position: 'absolute', top: 12, bottom: 12, left: 20, right: -7, borderRadius: SHEET_R, borderWidth: StyleSheet.hairlineWidth * 2, opacity: 0.9 },
  under2: { position: 'absolute', top: 24, bottom: 24, left: 40, right: -13, borderRadius: SHEET_R, borderWidth: StyleSheet.hairlineWidth * 2, opacity: 0.7 },
  next: { minHeight: 34, justifyContent: 'center', paddingHorizontal: 22 },
  nextText: { fontFamily: font.sans, fontSize: 13 },
  left: { flex: 1, fontFamily: font.sansMedium, fontSize: 15, fontVariant: ['tabular-nums'] },
  close: { width: 44, height: 44, alignItems: 'center', justifyContent: 'center' },
  body: { flex: 1, overflow: 'hidden' },
  deck: { flex: 1, marginTop: 14, marginHorizontal: 18, marginBottom: 6 },
  center: { flex: 1, alignItems: 'center', justifyContent: 'center', paddingHorizontal: 24 },
  note: { fontFamily: font.sans, fontSize: 16, textAlign: 'center' },
  foot: { paddingHorizontal: 16, paddingTop: 12, borderTopWidth: StyleSheet.hairlineWidth },
  targets: { flexDirection: 'row', gap: 10 },
  target: { flex: 1, minHeight: 56, borderRadius: 16, alignItems: 'center', justifyContent: 'center' },
  targetText: { fontFamily: font.sansSemi, fontSize: 16 },
});

// Clear (R2 3.8): one queue (Screener senders as deck cards, then needs-you, then Needs answer).
// Header: thin ring + "5 left", close. Threads: reader with swipe right Done / left Later, footer
// Done · Later · Reply. Next entry slides in from the right. Ends on Zero (once a day) or a pill.
import { useCallback, useEffect, useRef, useState, type ReactNode } from 'react';
import { Pressable, StyleSheet, Text, View } from 'react-native';
import { router } from 'expo-router';
import Animated, { useAnimatedStyle, useSharedValue, withSpring, withTiming } from 'react-native-reanimated';
import { useSafeAreaInsets } from 'react-native-safe-area-context';
import type { Op, Thread } from '../src/api/types';
import { useApi } from '../src/api/client';
import { usePalette } from '../src/actions/palette';
import { showPill } from '../src/actions/pill';
import { INFO_MS } from '../src/actions/pill-core.ts';
import { runOps } from '../src/actions/run';
import { buildQueue, ending, leftLabel, share, type Entry } from '../src/clear/queue-core.ts';
import { Reader } from '../src/clear/Reader';
import { zeroShownToday } from '../src/clear/zero-day';
import { DeckCard, type DeckHandle } from '../src/gestures/DeckCard';
import { DeckActions, decisionOp, type Decision } from '../src/gestures/DeckActions';
import { Close } from '../src/gestures/Glyphs';
import { Ring } from '../src/gestures/Ring';
import { SwipeRow } from '../src/gestures/SwipeRow';
import { fade, settle, useReducedMotion } from '../src/gestures/motion';
import { Later } from '../src/sheets/Later';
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
  useEffect(() => { ring.value = withTiming(share(pos, left), fade); }, [pos, left, ring]);

  const end = useCallback(async () => {
    if (endedRef.current) return;
    endedRef.current = true;
    await pending.current;
    if (!mounted.current) return; // closed while the last action ran: no navigation from a gone screen
    const open = lastOpen.current ?? homeOpen.current;
    if (ending(0, open, zeroShownToday(localDay(new Date()))) === 'zero') { router.replace('/zero'); return; }
    showPill({ kind: 'info', text: 'All clear', ms: INFO_MS });
    if (router.canGoBack()) router.back(); else router.replace('/today');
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
        <View style={s.ringBox}><Ring value={ring} size={18} stroke={2} color={pal.acc} track={pal.line} /></View>
        <Text style={[s.left, { color: pal.fg2 }]} accessibilityLiveRegion="polite">{queue ? leftLabel(left) : ''}</Text>
        <Pressable onPress={() => router.back()} accessibilityRole="button" accessibilityLabel="Close" hitSlop={12} style={s.close}>
          <Close color={pal.fg} />
        </Pressable>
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
              <SwipeRow item={entry.thread} pane parked={later} onDone={done} onLater={() => setLater(true)}>
                <Reader thread={entry.thread} />
              </SwipeRow>
            )}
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
        primary ? { backgroundColor: pal.acc } : { borderColor: pal.line2, borderWidth: 1 },
        { opacity: disabled ? 0.4 : pressed ? 0.7 : 1 },
      ]}
    >
      <Text style={[s.targetText, { color: primary ? pal.onAcc : pal.fg }]}>{label}</Text>
    </Pressable>
  );
}

const s = StyleSheet.create({
  screen: { flex: 1 },
  flex: { flex: 1 },
  head: { flexDirection: 'row', alignItems: 'center', paddingHorizontal: 16, minHeight: 44, gap: 10 },
  ringBox: { width: 24, alignItems: 'center' },
  left: { flex: 1, fontFamily: font.sansMedium, fontSize: 15, fontVariant: ['tabular-nums'] },
  close: { width: 44, height: 44, alignItems: 'center', justifyContent: 'center' },
  body: { flex: 1, overflow: 'hidden' },
  deck: { flex: 1, margin: 16 },
  center: { flex: 1, alignItems: 'center', justifyContent: 'center', paddingHorizontal: 24 },
  note: { fontFamily: font.sans, fontSize: 16, textAlign: 'center' },
  foot: { paddingHorizontal: 16, paddingTop: 12, borderTopWidth: StyleSheet.hairlineWidth },
  targets: { flexDirection: 'row', gap: 10 },
  target: { flex: 1, minHeight: 56, borderRadius: 16, alignItems: 'center', justifyContent: 'center' },
  targetText: { fontFamily: font.sansSemi, fontSize: 16 },
});

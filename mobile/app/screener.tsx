// Screener deck (R2 3.7): one card per sender, two more stacked behind (lower, smaller). Swipe right = let in,
// left = block; the buttons do the same (Feed / Records = let in there). Ends with a calm line,
// a success haptic and back to Today.
import { useCallback, useEffect, useRef, useState } from 'react';
import { Pressable, StyleSheet, Text, View } from 'react-native';
import { goBack } from '../src/nav/back';
import Animated, { FadeIn } from 'react-native-reanimated';
import { useSafeAreaInsets } from 'react-native-safe-area-context';
import type { Sender } from '../src/api/types';
import { useApi } from '../src/api/client';
import { haptics } from '../src/actions/haptics';
import { usePalette } from '../src/actions/palette';
import { runOps } from '../src/actions/run';
import { DeckCard, type DeckHandle } from '../src/gestures/DeckCard';
import { DeckActions, decisionOp, type Decision } from '../src/gestures/DeckActions';
import { Close } from '../src/gestures/Glyphs';
import { allowTarget } from '../src/gestures/deck-core';
import { font } from '../src/theme/tokens';

const END_MS = 900;

export default function ScreenerScreen() {
  const api = useApi();
  const pal = usePalette();
  const insets = useSafeAreaInsets();
  const [senders, setSenders] = useState<Sender[] | null>(null);
  const [failed, setFailed] = useState(false);
  const [i, setI] = useState(0);
  const [ended, setEnded] = useState(false);
  const top = useRef<DeckHandle>(null);
  const busy = useRef(false);
  const endTimer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  useEffect(() => () => clearTimeout(endTimer.current), []);

  const load = useCallback(() => {
    setFailed(false);
    api.screener().then((r) => setSenders(r.senders), () => setFailed(true));
  }, [api]);
  useEffect(load, [load]);

  const finish = useCallback((cheer: boolean) => {
    setEnded(true);
    if (cheer) haptics.success();
    clearTimeout(endTimer.current);
    endTimer.current = setTimeout(() => goBack(), END_MS);
  }, []);

  useEffect(() => { if (senders && senders.length === 0) finish(false); }, [senders, finish]);

  const apply = useCallback((d: Decision) => {
    if (!senders) return;
    const s = senders[i];
    busy.current = false;
    if (!s) return;
    // F5: "let in" follows the sender's suggested destination (machine mail to Feed / Records / Done)
    const { label, op } = decisionOp(d === 'allow' ? allowTarget(s.suggest) : d, s.addr);
    runOps([op], label, { hide: s.thread_ids }).catch(() => {});
    const next = i + 1;
    setI(next);
    if (next >= senders.length) finish(true);
  }, [senders, i, finish]);

  const press = (d: Decision) => {
    if (busy.current || !top.current) return;
    // the filled button is the suggestion: it does what a right swipe does
    const go: Decision = senders && d === allowTarget(senders[i]?.suggest) ? 'allow' : d;
    busy.current = top.current.fling(d === 'block' ? 'left' : 'right', () => apply(go));
  };

  const total = senders?.length ?? 0;
  const visible = senders ? senders.slice(i, i + 3).reverse() : [];

  return (
    <View style={[s.screen, { backgroundColor: pal.bg, paddingTop: insets.top + 8, paddingBottom: insets.bottom + 12 }]}>
      <View style={s.head}>
        <View style={s.side} />
        <Text style={[s.count, { color: pal.mut }]} accessibilityLiveRegion="polite">
          {senders && !ended && total ? `${Math.min(i + 1, total)} of ${total}` : ''}
        </Text>
        <Pressable onPress={() => goBack()} accessibilityRole="button" accessibilityLabel="Close" hitSlop={12} style={s.side}>
          <Close color={pal.fg} />
        </Pressable>
      </View>

      <View style={s.deck}>
        {ended ? (
          <Animated.View entering={FadeIn.duration(260)} style={s.center}>
            <Text style={[s.end, { color: pal.fg }]}>{total ? 'All senders screened.' : 'No one is waiting.'}</Text>
          </Animated.View>
        ) : failed ? (
          <Pressable onPress={load} style={s.center} accessibilityRole="button" accessibilityLabel="Retry">
            <Text style={[s.note, { color: pal.mut }]}>Couldn't load the Screener. <Text style={{ color: pal.accText }}>Retry</Text></Text>
          </Pressable>
        ) : !senders ? (
          <View style={s.center}><Text style={[s.note, { color: pal.mut }]}>Loading…</Text></View>
        ) : (
          visible.map((snd) => {
            const depth = senders.indexOf(snd) - i;
            return (
              <DeckCard
                key={snd.addr}
                ref={depth === 0 ? top : undefined}
                sender={snd}
                depth={depth}
                active={depth === 0}
                onAllow={() => apply('allow')}
                onBlock={() => apply('block')}
              />
            );
          })
        )}
      </View>

      <View style={s.foot}>
        <DeckActions onDecide={press} disabled={!senders || ended || i >= total}
          primary={senders?.[i]?.suggest === 'done' ? 'records' : allowTarget(senders?.[i]?.suggest) as Decision} />
      </View>
    </View>
  );
}

const s = StyleSheet.create({
  screen: { flex: 1 },
  head: { flexDirection: 'row', alignItems: 'center', paddingHorizontal: 16, minHeight: 44 },
  side: { width: 44, height: 44, alignItems: 'center', justifyContent: 'center' },
  count: { flex: 1, textAlign: 'center', fontFamily: font.sansMedium, fontSize: 15, fontVariant: ['tabular-nums'] },
  deck: { flex: 1, marginHorizontal: 18, marginTop: 10, marginBottom: 40 },
  center: { flex: 1, alignItems: 'center', justifyContent: 'center', paddingHorizontal: 24 },
  end: { fontFamily: font.serif, fontSize: 30, textAlign: 'center' },
  note: { fontFamily: font.sans, fontSize: 16, textAlign: 'center' },
  foot: { paddingHorizontal: 16 },
});

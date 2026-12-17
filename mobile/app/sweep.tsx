// Sweep (zero plan F1): open mail as batches, best first, each with one suggested action. A deck of
// batch cards: swipe right = the suggestion, left = skip (keep for today), tap = the options sheet
// (alternatives, "+ rule", the subjects). The one-time setup card (notice rules, Feed expiry) comes
// first when the server offers it. Ends on Zero when nothing is open, else on a calm end card.
import { useCallback, useEffect, useRef, useState } from 'react';
import { Pressable, ScrollView, StyleSheet, Text, View } from 'react-native';
import { router } from 'expo-router';
import Animated, { FadeIn } from 'react-native-reanimated';
import { useSafeAreaInsets } from 'react-native-safe-area-context';
import type { Sweep, SweepBatch, SweepChoice } from '../src/api/types';
import { useApi } from '../src/api/client';
import { haptics } from '../src/actions/haptics';
import { usePalette } from '../src/actions/palette';
import { onActions, runOps } from '../src/actions/run';
import { showPill } from '../src/actions/pill';
import { ERROR_MS } from '../src/actions/pill-core';
import { invalidate, useHome, useSweep } from '../src/data/queries';
import { Close } from '../src/gestures/Glyphs';
import { goBack } from '../src/nav/back';
import { BottomSheet } from '../src/sheets/BottomSheet';
import { ActionRow } from '../src/sheets/ActionRow';
import { brand, font } from '../src/theme/tokens';
import { SweepCard, type SweepHandle } from '../src/sweep/SweepCard';
import {
  NOTICE_KINDS, actionLabel, choiceKey, deck, headline, opFor, pillText, restored, setupIn, start, take, type DeckState,
} from '../src/sweep/sweep-core.ts';

const now = () => Math.floor(Date.now() / 1000);

export default function SweepScreen() {
  const api = useApi();
  const pal = usePalette();
  const insets = useSafeAreaInsets();
  const q = useSweep();
  const home = useHome();
  const [st, setSt] = useState<DeckState | null>(null);
  const [first, setFirst] = useState<Sweep | null>(null);
  const [rules, setRules] = useState<Record<string, boolean>>({});
  const [sheet, setSheet] = useState<SweepBatch | null>(null);
  const [setup, setSetup] = useState<'offer' | 'done' | null>(null);
  const top = useRef<SweepHandle>(null);
  const busy = useRef(false);

  useEffect(() => {
    if (!q.data) return;
    setSt((prev) => start(q.data.batches, prev ?? undefined));
    setFirst((f) => f ?? q.data);
    setSetup((s) => s ?? (q.data.setup.notice_rules || q.data.setup.feed_expire ? 'offer' : 'done'));
  }, [q.data]);

  // Undo of a batch (pill) puts its card back on top.
  useEffect(() => onActions((e) => { if (e.type === 'restore') setSt((s) => (s ? restored(s, e.ids) : s)); }), []);

  const cards = st ? deck(st) : [];
  const cur = cards[0];
  const ruleOn = (b: SweepBatch) => rules[b.id] ?? true;

  const act = useCallback((b: SweepBatch, c: SweepChoice) => {
    busy.current = false;
    setSheet(null);
    setSt((s) => (s ? take(s, b.id) : s));
    runOps([opFor(b, c, rules[b.id] ?? true, now())], pillText(b, c)).catch(() => {});
  }, [rules]);

  const press = (c: SweepChoice | 'skip') => {
    if (!cur || busy.current) return;
    const choice: SweepChoice = c === 'skip' ? { action: 'keep' } : c;
    if (!top.current) { act(cur, choice); return; }
    busy.current = top.current.fling(c === 'skip' || c.action === 'keep' ? 'left' : 'right', () => act(cur, choice));
  };

  const ended = !!st && setup === 'done' && cards.length === 0;
  const zero = ended && (home.data?.open ?? 1) === 0;
  useEffect(() => {
    if (!zero) return;
    haptics.success();
    const t = setTimeout(() => router.replace('/zero'), 700);
    return () => clearTimeout(t);
  }, [zero]);

  const total = st ? st.handled + cards.length : 0;

  return (
    <View style={[s.screen, { backgroundColor: pal.bg, paddingTop: insets.top + 8, paddingBottom: insets.bottom + 12 }]}>
      <View style={s.head}>
        <View style={s.side} />
        <Text style={[s.count, { color: pal.mut }]} accessibilityLiveRegion="polite">
          {st && cur && setup === 'done' ? `${st.handled + 1} of ${total}` : 'Sweep'}
        </Text>
        <Pressable onPress={() => goBack('/today')} accessibilityRole="button" accessibilityLabel="Close" hitSlop={12} style={s.side}>
          <Close color={pal.fg} />
        </Pressable>
      </View>
      {first && setup === 'done' && !ended ? (
        <Text style={[s.sub, { color: pal.fg2 }]} testID="sweep-headline">{headline(first)}</Text>
      ) : null}

      <View style={s.deck}>
        {q.isError && !st ? (
          <Pressable onPress={() => void q.refetch()} style={s.center} accessibilityRole="button" accessibilityLabel="Retry">
            <Text style={[s.note, { color: pal.mut }]}>Couldn't load the Sweep. <Text style={{ color: pal.accText }}>Retry</Text></Text>
          </Pressable>
        ) : !st || setup === null ? (
          <View style={s.center}><Text style={[s.note, { color: pal.mut }]}>Loading…</Text></View>
        ) : setup === 'offer' && first ? (
          <Setup sweep={first} onDone={() => setSetup('done')} />
        ) : ended ? (
          <Animated.View entering={FadeIn.duration(260)} style={s.center} testID="sweep-end">
            <Text style={[s.end, { color: pal.fg }]}>{st.handled ? 'Swept.' : 'Nothing to sweep.'}</Text>
            <Text style={[s.note, { color: pal.mut, marginTop: 10 }]}>
              {zero ? 'Inbox zero.' : `${st.handled} ${st.handled === 1 ? 'batch' : 'batches'} handled · what is left needs you`}
            </Text>
            <Pressable onPress={() => router.replace('/today')} accessibilityRole="button" style={[s.cta, { backgroundColor: brand.lime, marginTop: 28, paddingHorizontal: 28 }]}>
              <Text style={[s.ctaText, { color: brand.ink }]}>Back to Today</Text>
            </Pressable>
          </Animated.View>
        ) : (
          cards.slice(0, 3).reverse().map((b) => {
            const depth = cards.indexOf(b);
            return (
              <SweepCard key={b.id} ref={depth === 0 ? top : undefined} batch={b} depth={depth} rule={ruleOn(b)}
                onAct={() => act(b, b.suggest)} onSkip={() => act(b, { action: 'keep' })} onOpen={() => setSheet(b)} />
            );
          })
        )}
      </View>

      {setup === 'done' && cur && !ended ? (
        <View style={s.foot}>
          <Pressable testID="sweep-skip" onPress={() => press('skip')} accessibilityRole="button" accessibilityLabel="Skip, keep for today"
            style={({ pressed }) => [s.btn, { borderColor: pal.line2, opacity: pressed ? 0.7 : 1 }]}>
            <Text style={[s.btnText, { color: pal.fg }]}>Skip</Text>
          </Pressable>
          <Pressable testID="sweep-options" onPress={() => setSheet(cur)} accessibilityRole="button" accessibilityLabel="More options"
            style={({ pressed }) => [s.btn, { borderColor: pal.line2, opacity: pressed ? 0.7 : 1 }]}>
            <Text style={[s.btnText, { color: pal.fg }]}>Options</Text>
          </Pressable>
          <Pressable testID="sweep-act" onPress={() => press(cur.suggest)} accessibilityRole="button" accessibilityLabel={actionLabel(cur.suggest)}
            style={({ pressed }) => [s.cta, { flex: 1.8, opacity: pressed ? 0.8 : 1, backgroundColor: brand.lime }]}>
            <Text style={[s.ctaText, { color: brand.ink }]} numberOfLines={1}>{actionLabel(cur.suggest)}</Text>
          </Pressable>
        </View>
      ) : null}

      <BottomSheet open={!!sheet} onClose={() => setSheet(null)} title={sheet?.title}>
        {sheet ? (
          <ScrollView style={{ maxHeight: 520 }}>
            <Text style={[s.why, { color: pal.mut }]}>{sheet.why}</Text>
            {[sheet.suggest, ...sheet.alts.filter((a) => choiceKey(a) !== choiceKey(sheet.suggest))].map((c, i) => (
              <View key={choiceKey(c)} testID={`sweep-alt-${choiceKey(c)}`}>
                <ActionRow label={actionLabel(c)} sub={i === 0 ? 'Suggested' : undefined} danger={c.action === 'delete' || c.action === 'unsub_delete'}
                  onPress={() => { setSheet(null); press(c); }} />
              </View>
            ))}
            {sheet.rule ? (
              <Pressable testID="sweep-rule-toggle" onPress={() => setRules((r) => ({ ...r, [sheet.id]: !ruleOn(sheet) }))}
                accessibilityRole="switch" accessibilityState={{ checked: ruleOn(sheet) }} accessibilityLabel={`Also save the rule: ${sheet.rule.text}`}
                style={[s.ruleRow, { borderBottomColor: pal.line }]}>
                <View style={[s.box, { borderColor: pal.fg2, backgroundColor: ruleOn(sheet) ? pal.fg : 'transparent' }]}>
                  {ruleOn(sheet) ? <Text style={{ color: pal.bg, fontSize: 13, fontFamily: font.sansSemi }}>✓</Text> : null}
                </View>
                <View style={{ flex: 1 }}>
                  <Text style={[s.ruleText, { color: pal.fg }]}>+ rule</Text>
                  <Text style={[s.why, { color: pal.mut, paddingHorizontal: 0, paddingBottom: 0 }]}>{`${sheet.rule.text} · with the suggested action only`}</Text>
                </View>
              </Pressable>
            ) : null}
            <Text style={[s.label, { color: pal.mut }]}>{`In this batch · ${sheet.count}`}</Text>
            {sheet.sample.map((m) => (
              <Text key={m.id} style={[s.sample, { color: pal.fg2, borderBottomColor: pal.line }]} numberOfLines={2}>{m.subject}</Text>
            ))}
          </ScrollView>
        ) : null}
      </BottomSheet>
    </View>
  );

}

function Setup({ sweep, onDone }: { sweep: Sweep; onDone: () => void }) {
  const api = useApi();
  const pal = usePalette();
  const [kinds, setKinds] = useState<string[]>(NOTICE_KINDS.map((k) => k.kind));
  const [feed, setFeed] = useState(true);
  const [saving, setSaving] = useState(false);
  const on = async () => {
    setSaving(true);
    try {
      await api.sweepSetup(setupIn({ kinds, feed }, sweep.setup));
      haptics.success();
      showPill({ kind: 'info', text: 'Rules on · edit them in Rules' });
      invalidate('rules', 'sweep');
    } catch {
      haptics.warning();
      showPill({ kind: 'error', text: "Couldn't save the rules", ms: ERROR_MS });
    }
    setSaving(false);
    onDone();
  };
  const row = (key: string, label: string, does: string, checked: boolean, flip: () => void) => (
    <Pressable key={key} testID={`sweep-setup-${key}`} onPress={flip} accessibilityRole="checkbox" accessibilityState={{ checked }}
      accessibilityLabel={`${label}: ${does}`} style={[s.ruleRow, { borderBottomColor: pal.line }]}>
      <View style={[s.box, { borderColor: pal.fg2, backgroundColor: checked ? pal.fg : 'transparent' }]}>
        {checked ? <Text style={{ color: pal.bg, fontSize: 13, fontFamily: font.sansSemi }}>✓</Text> : null}
      </View>
      <View style={{ flex: 1 }}>
        <Text style={[s.ruleText, { color: pal.fg }]}>{label}</Text>
        <Text style={[s.does, { color: pal.mut }]}>{does}</Text>
      </View>
    </Pressable>
  );
  return (
    <View testID="sweep-setup" style={[s.setup, { backgroundColor: pal.card, borderColor: pal.edge }]}>
      <ScrollView contentContainerStyle={{ padding: 22 }}>
        <Text style={[s.setupTitle, { color: pal.fg }]}>Notices handle themselves</Text>
        <Text style={[s.does, { color: pal.fg2, fontSize: 15, lineHeight: 21, marginTop: 8, marginBottom: 10 }]}>
          Codes, parcels and CI runs stop piling up. These become plain rules you can change in Rules.
        </Text>
        {sweep.setup.notice_rules ? NOTICE_KINDS.map((k) => row(k.kind, k.label, k.does, kinds.includes(k.kind),
          () => setKinds((ks) => (ks.includes(k.kind) ? ks.filter((x) => x !== k.kind) : [...ks, k.kind])))) : null}
        {sweep.setup.feed_expire ? row('feed', 'Old Feed mail', 'Unread Feed after 7 days and Records after 30 days go to Done', feed, () => setFeed((f) => !f)) : null}
      </ScrollView>
      <View style={[s.foot, { paddingHorizontal: 18, paddingBottom: 18 }]}>
        <Pressable testID="sweep-setup-later" onPress={onDone} accessibilityRole="button" style={[s.btn, { borderColor: pal.line2 }]}>
          <Text style={[s.btnText, { color: pal.fg }]}>Not now</Text>
        </Pressable>
        <Pressable testID="sweep-setup-on" disabled={saving} onPress={() => void on()} accessibilityRole="button" accessibilityLabel="Turn on"
          style={[s.cta, { flex: 1.8, backgroundColor: brand.lime, opacity: saving ? 0.6 : 1 }]}>
          <Text style={[s.ctaText, { color: brand.ink }]}>Turn on</Text>
        </Pressable>
      </View>
    </View>
  );
}

const s = StyleSheet.create({
  screen: { flex: 1 },
  head: { flexDirection: 'row', alignItems: 'center', paddingHorizontal: 16, minHeight: 44 },
  side: { width: 44, height: 44, alignItems: 'center', justifyContent: 'center' },
  count: { flex: 1, textAlign: 'center', fontFamily: font.sansMedium, fontSize: 15, fontVariant: ['tabular-nums'] },
  sub: { textAlign: 'center', fontFamily: font.sans, fontSize: 14, marginTop: 2 },
  deck: { flex: 1, marginHorizontal: 18, marginTop: 14, marginBottom: 34 },
  center: { flex: 1, alignItems: 'center', justifyContent: 'center', paddingHorizontal: 24 },
  end: { fontFamily: font.serif, fontSize: 34, textAlign: 'center' },
  note: { fontFamily: font.sans, fontSize: 16, textAlign: 'center' },
  foot: { flexDirection: 'row', gap: 8, paddingHorizontal: 16 },
  btn: { flex: 1, minHeight: 52, borderRadius: 14, borderWidth: 1, alignItems: 'center', justifyContent: 'center', paddingHorizontal: 6 },
  btnText: { fontFamily: font.sansSemi, fontSize: 15 },
  cta: { minHeight: 52, borderRadius: 14, alignItems: 'center', justifyContent: 'center', paddingHorizontal: 10 },
  ctaText: { fontFamily: font.sansSemi, fontSize: 15 },
  why: { fontFamily: font.sans, fontSize: 14, paddingHorizontal: 4, paddingBottom: 6 },
  ruleRow: { flexDirection: 'row', alignItems: 'center', gap: 12, minHeight: 56, paddingVertical: 10, paddingHorizontal: 4, borderBottomWidth: StyleSheet.hairlineWidth },
  box: { width: 22, height: 22, borderRadius: 6, borderWidth: 1.5, alignItems: 'center', justifyContent: 'center' },
  ruleText: { fontFamily: font.sansMedium, fontSize: 16 },
  does: { fontFamily: font.sans, fontSize: 13, marginTop: 2 },
  label: { fontFamily: font.sansMedium, fontSize: 12, letterSpacing: 0.5, textTransform: 'uppercase', marginTop: 18, marginBottom: 4, paddingHorizontal: 4 },
  sample: { fontFamily: font.serif, fontSize: 16, paddingVertical: 10, paddingHorizontal: 4, borderBottomWidth: StyleSheet.hairlineWidth },
  setup: { flex: 1, borderRadius: 26, borderWidth: StyleSheet.hairlineWidth * 2, overflow: 'hidden' },
  setupTitle: { fontFamily: font.serif, fontSize: 28, lineHeight: 34 },
});

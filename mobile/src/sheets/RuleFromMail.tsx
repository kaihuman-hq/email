// Create rule from this mail: "When" = the server's candidate conditions (match all), "Do" = Add
// label / Done / Move to… / Delete in…, a live "N conversations match" (300 ms debounce), the
// rule name, "Also apply to mail already here", and Create at the bottom (thumb zone).
import { useEffect, useMemo, useRef, useState } from 'react';
import { Pressable, ScrollView, StyleSheet, Switch, Text, TextInput, View, useWindowDimensions } from 'react-native';
import type { Cond, Container, FromThread, RuleAction } from '../api/types';
import { useApi } from '../api/client';
import { usePalette } from '../actions/palette';
import { haptics } from '../actions/haptics';
import { showPill } from '../actions/pill';
import { ERROR_MS, INFO_MS } from '../actions/pill-core.ts';
import { queryClient } from '../data/cache';
import { useConfig } from '../data/queries-triage';
import { brand } from '../theme';
import { font } from '../theme/tokens';
import { VIEW_TITLE } from '../ui/views';
import { isAppLabel } from './picker-core.ts';
import { BottomSheet } from './BottomSheet';

const MOVES: Container[] = ['needs-answer', 'waiting', 'feed', 'paper-trail'];
const DAYS = [7, 30, 90];

function Chip({ label, on, onPress, role = 'checkbox', a11y }: {
  label: string; on: boolean; onPress: () => void; role?: 'checkbox' | 'radio'; a11y?: string;
}) {
  const pal = usePalette();
  return (
    <Pressable onPress={onPress} accessibilityRole={role} accessibilityLabel={a11y ?? label}
      accessibilityState={role === 'checkbox' ? { checked: on } : { checked: on, selected: on }}
      style={({ pressed }) => [s.chip, {
        borderColor: on ? pal.acc : pal.line2, backgroundColor: on ? pal.accSub : pressed ? pal.pane : 'transparent',
      }]}>
      <Text style={[s.chipText, { color: on ? pal.accText : pal.fg }]}>{label}</Text>
    </Pressable>
  );
}

export function RuleFromMail({ open, onClose, threadId }: { open: boolean; onClose: () => void; threadId: string }) {
  const api = useApi();
  const pal = usePalette();
  const cfg = useConfig();
  const { height } = useWindowDimensions();
  const [data, setData] = useState<FromThread | null>(null);
  const [loadErr, setLoadErr] = useState(false);
  const [checked, setChecked] = useState<Set<string>>(new Set());
  const [label, setLabel] = useState('');
  const [labelOn, setLabelOn] = useState(false);
  const [archive, setArchive] = useState(false);
  const [move, setMove] = useState<Container | null>(null);
  const [days, setDays] = useState<number | null>(null);
  const [name, setName] = useState('');
  const [apply, setApply] = useState(true);
  const [count, setCount] = useState<number | null>(null);
  const [counting, setCounting] = useState(false);
  const [busy, setBusy] = useState(false);
  const seq = useRef(0);
  /** The rule made by this sheet: a retry after a failed apply only re-runs apply (no second rule). */
  const created = useRef<string | null>(null);

  useEffect(() => {
    if (!open) return;
    let live = true;
    setData(null); setLoadErr(false); setLabel(''); setLabelOn(false); setArchive(false); setMove(null); setDays(null);
    setApply(true); setCount(null); setBusy(false);
    created.current = null;
    api.ruleFromThread(threadId).then((d) => {
      if (!live) return;
      setData(d);
      setName(d.name);
      setChecked(new Set(d.candidates.filter((c) => c.checked).map((c) => c.id)));
    }).catch(() => { if (live) setLoadErr(true); });
    return () => { live = false; };
  }, [open, threadId, api]);

  const conditions: Cond[] = useMemo(
    () => (data?.candidates ?? []).filter((c) => checked.has(c.id)).map((c) => c.condition),
    [data, checked],
  );
  const condKey = JSON.stringify(conditions);

  useEffect(() => {
    if (!open || !data) return;
    const my = ++seq.current;
    if (!conditions.length) { setCount(null); setCounting(false); return; }
    setCounting(true);
    const t = setTimeout(() => {
      api.rulePreview({ match: 'all', conditions })
        .then((m) => { if (seq.current === my) { setCount(m.n); setCounting(false); } })
        .catch(() => { if (seq.current === my) { setCount(null); setCounting(false); } });
    }, 300);
    return () => clearTimeout(t);
  }, [condKey, open, data]); // eslint-disable-line react-hooks/exhaustive-deps

  const actions: RuleAction[] = [];
  if (labelOn && label.trim()) actions.push({ type: 'add_label', label: label.trim() });
  if (archive) actions.push({ type: 'archive' });
  if (move) actions.push({ type: 'move', container: move });
  if (days) actions.push({ type: 'delete_after', days });
  const labelMissing = labelOn && !label.trim();
  const ready = !!data && conditions.length > 0 && actions.length > 0 && !labelMissing && !!name.trim() && !busy;

  const flip = (id: string) => {
    haptics.armed();
    setChecked((cur) => { const n = new Set(cur); if (n.has(id)) n.delete(id); else n.add(id); return n; });
  };
  const labels = (cfg.data?.labels ?? []).map((l) => l.name).filter((n) => !isAppLabel(n)).slice(0, 12);

  const create = async () => {
    if (!ready) return;
    setBusy(true);
    let id = created.current;
    if (!id) {
      try {
        id = (await api.ruleCreate({ name: name.trim(), enabled: true, conditions: { match: 'all', conditions }, actions })).id;
        created.current = id;
      } catch {
        haptics.warning();
        showPill({ kind: 'error', text: 'Could not create the rule', ms: ERROR_MS });
        setBusy(false);
        return;
      }
    }
    let text = 'Rule created';
    if (apply) {
      try {
        const m = await api.ruleApply(id);
        text = `Rule created · applied to ${m.n}`;
        for (const k of [['list'], ['home'], ['thread'], ['config']]) queryClient.invalidateQueries({ queryKey: k });
      } catch {
        // The rule exists; Create again only retries the apply.
        haptics.warning();
        showPill({ kind: 'error', text: 'Rule created · not applied', ms: ERROR_MS });
        setBusy(false);
        return;
      }
    }
    haptics.success();
    showPill({ kind: 'info', text, ms: INFO_MS });
    onClose();
  };

  const countText = !conditions.length ? 'Pick at least one condition'
    : counting || count === null ? 'Counting…'
      : `${count} conversation${count === 1 ? '' : 's'} match`;

  return (
    <BottomSheet open={open} onClose={onClose} title="Create rule">
      {loadErr ? <Text style={[s.note, { color: pal.bad }]} accessibilityRole="alert">Could not load the suggestions.</Text> : null}
      {!data && !loadErr ? <Text style={[s.note, { color: pal.mut }]}>Loading…</Text> : null}
      {data ? (
        <>
          <ScrollView style={{ maxHeight: height * 0.55 }} keyboardShouldPersistTaps="handled">
            <Text style={[s.head, { color: pal.mut }]} accessibilityRole="header">When</Text>
            <View style={s.wrap}>
              {data.candidates.map((c) => <Chip key={c.id} label={c.label} on={checked.has(c.id)} onPress={() => flip(c.id)} />)}
            </View>
            <Text style={[s.count, { color: pal.fg2 }]} accessibilityLiveRegion="polite">{countText}</Text>

            <Text style={[s.head, { color: pal.mut }]} accessibilityRole="header">Do</Text>
            <View style={s.wrap}>
              <Chip label="Add label" on={labelOn} onPress={() => { haptics.armed(); setLabelOn((v) => !v); }} />
              <Chip label="Done (archive)" on={archive} onPress={() => { haptics.armed(); setArchive((v) => !v); setMove(null); }} />
            </View>
            {labelOn ? (
              <View style={{ gap: 8, marginTop: 8 }}>
                <TextInput value={label} onChangeText={setLabel} placeholder="Choose or type a label" placeholderTextColor={pal.mut}
                  accessibilityLabel="Label name" autoCapitalize="none" autoCorrect={false}
                  style={[s.input, { color: pal.fg, borderColor: pal.line2, backgroundColor: pal.pane }]} />
                {labels.length ? (
                  <View style={s.wrap}>
                    {labels.map((l) => <Chip key={l} label={l} role="radio" on={label.trim() === l} onPress={() => { haptics.armed(); setLabel(l); }} />)}
                  </View>
                ) : null}
              </View>
            ) : null}
            <Text style={[s.sub, { color: pal.mut }]}>Move to…</Text>
            <View style={s.wrap}>
              {MOVES.map((c) => (
                <Chip key={c} label={VIEW_TITLE[c]} role="radio" a11y={`Move to ${VIEW_TITLE[c]}`} on={move === c}
                  onPress={() => { haptics.armed(); setMove((v) => (v === c ? null : c)); setArchive(false); }} />
              ))}
            </View>
            <Text style={[s.sub, { color: pal.mut }]}>Delete in…</Text>
            <View style={s.wrap}>
              {DAYS.map((d) => (
                <Chip key={d} label={`${d} days`} role="radio" a11y={`Delete in ${d} days`} on={days === d}
                  onPress={() => { haptics.armed(); setDays((v) => (v === d ? null : d)); }} />
              ))}
            </View>

            <Text style={[s.head, { color: pal.mut }]} accessibilityRole="header">Name</Text>
            <TextInput value={name} onChangeText={setName} accessibilityLabel="Rule name" placeholder="Rule name" placeholderTextColor={pal.mut}
              style={[s.input, { color: pal.fg, borderColor: pal.line2, backgroundColor: pal.pane }]} />
            <View style={s.switchRow}>
              <Text style={[s.switchText, { color: pal.fg }]}>Also apply to mail already here</Text>
              <Switch value={apply} onValueChange={(v) => { haptics.armed(); setApply(v); }} accessibilityLabel="Also apply to mail already here" />
            </View>
          </ScrollView>
          <Pressable onPress={create} disabled={!ready} accessibilityRole="button" accessibilityLabel="Create"
            accessibilityState={{ disabled: !ready }}
            style={({ pressed }) => [s.create, { backgroundColor: brand.lime, opacity: !ready ? 0.4 : pressed ? 0.75 : 1 }]}>
            <Text style={[s.createText, { color: brand.ink }]}>{busy ? 'Creating…' : 'Create'}</Text>
          </Pressable>
        </>
      ) : null}
    </BottomSheet>
  );
}

const s = StyleSheet.create({
  note: { fontFamily: font.sans, fontSize: 15, paddingVertical: 12 },
  head: { fontFamily: font.sansSemi, fontSize: 12, letterSpacing: 0, marginTop: 14, marginBottom: 8 },
  sub: { fontFamily: font.sansMedium, fontSize: 13, marginTop: 12, marginBottom: 6 },
  wrap: { flexDirection: 'row', flexWrap: 'wrap', gap: 8 },
  chip: { minHeight: 44, borderWidth: 1, borderRadius: 999, paddingHorizontal: 14, paddingVertical: 8, justifyContent: 'center', maxWidth: '100%' },
  chipText: { fontFamily: font.sansMedium, fontSize: 15 },
  count: { fontFamily: font.sans, fontSize: 15, marginTop: 10 },
  input: { fontFamily: font.sans, fontSize: 17, borderWidth: 1, borderRadius: 12, paddingHorizontal: 14, minHeight: 48 },
  switchRow: { flexDirection: 'row', alignItems: 'center', gap: 12, minHeight: 52, marginTop: 10 },
  switchText: { flex: 1, fontFamily: font.sansMedium, fontSize: 16 },
  create: { minHeight: 52, borderRadius: 14, alignItems: 'center', justifyContent: 'center', marginTop: 12, paddingVertical: 10 },
  createText: { fontFamily: font.sansSemi, fontSize: 16 },
});

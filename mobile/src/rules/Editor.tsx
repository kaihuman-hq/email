// Rule editor sheet: name, match all / any, conditions, actions, a live sentence, Save (disabled with
// the reason), and a two-step Delete. Regex conditions are shown, not edited ("Edit on the web").
import { useEffect, useMemo, useState } from 'react';
import { Pressable, TextInput, View } from 'react-native';
import type { Container, Rule, RuleAction } from '../api/types';
import type { RuleField } from '../api/types-manage';
import { useApi } from '../api/client';
import { haptics } from '../actions/haptics';
import { invalidate } from '../data/queries';
import { gutter, useTheme } from '../theme';
import { Button } from '../ui/Button';
import { Hairline } from '../ui/Hairline';
import { Sheet, SheetItem } from '../ui/Sheet';
import { T } from '../ui/T';
import { canEdit, fromRule, isAdvanced, toInput, type EditorForm } from './editor-core';
import {
  ADVANCED_OPS, DOMAIN_OPS, FIELDS, PLAIN_OPS, describeAct, describeCond, opLabel, sentence, valueless, type UiCond, type UiField,
} from './rule-text-core';

const CONTAINERS: [Container, string][] = [
  ['needs-answer', 'Needs answer'], ['waiting', 'Waiting'], ['feed', 'Feed'], ['paper-trail', 'Records'], ['done', 'Done'],
];
const ADD: [string, string][] = [
  ['add_label', 'Add label'], ['remove_label', 'Remove label'], ['archive', 'Move to Done'], ['mark_read', 'Mark read'],
  ['move', 'Move to…'], ['delete_after', 'Delete after N days'],
];

function Chip({ label, onPress, selected, hint }: { label: string; onPress: () => void; selected?: boolean; hint?: string }) {
  const { c } = useTheme();
  return (
    <Pressable onPress={onPress} accessibilityRole="button" accessibilityLabel={hint ? `${hint}: ${label}` : label}
      accessibilityState={{ selected }}
      style={({ pressed }) => ({ minHeight: 44, paddingHorizontal: 14, borderRadius: 22, justifyContent: 'center',
        borderWidth: 1, borderColor: selected ? c.acc : c.line2, backgroundColor: selected ? c.accSub : pressed ? c.line : 'transparent' })}>
      <T v="meta" weight="medium" c={selected ? 'accText' : 'fg'}>{label}</T>
    </Pressable>
  );
}

function Input({ value, onChange, placeholder, label, keyboardType }: {
  value: string; onChange: (v: string) => void; placeholder: string; label: string; keyboardType?: 'numeric';
}) {
  const { c, t } = useTheme();
  return (
    <TextInput value={value} onChangeText={onChange} placeholder={placeholder} placeholderTextColor={c.mut}
      accessibilityLabel={label} autoCapitalize="none" autoCorrect={false} keyboardType={keyboardType}
      style={[t.row1, { minHeight: 44, borderRadius: 12, borderWidth: 1, borderColor: c.line2, paddingHorizontal: 12, color: c.fg }]} />
  );
}

function Pick<K extends string>({ title, options, value, onPick }: {
  title: string; options: readonly (readonly [K, string])[]; value: string; onPick: (k: K) => void;
}) {
  const [open, setOpen] = useState(false);
  const cur = options.find(([k]) => k === value)?.[1] ?? value;
  return (
    <View>
      <Chip label={cur} hint={title} onPress={() => setOpen(!open)} selected={open} />
      {open ? (
        <View style={{ marginTop: 4 }}>
          {options.map(([k, l]) => <SheetItem key={k} label={l} selected={k === value} onPress={() => { onPick(k); setOpen(false); }} />)}
        </View>
      ) : null}
    </View>
  );
}

export function RuleEditor({ rule, onClose }: { rule: Rule | null; onClose: () => void }) {
  const api = useApi();
  const { c } = useTheme();
  const [f, setF] = useState<EditorForm | null>(null);
  const [adding, setAdding] = useState(false);
  const [confirm, setConfirm] = useState(false);
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState('');
  useEffect(() => { setF(rule ? fromRule(rule) : null); setAdding(false); setConfirm(false); setErr(''); }, [rule]);

  const checked = useMemo(() => (f ? toInput(f) : null), [f]);
  const set = (p: Partial<EditorForm>) => setF((cur) => (cur ? { ...cur, ...p } : cur));
  const setCond = (i: number, p: Partial<UiCond>) => f && set({ conds: f.conds.map((x, k) => (k === i ? { ...x, ...p } : x)) });
  const setAct = (i: number, a: RuleAction) => f && set({ acts: f.acts.map((x, k) => (k === i ? a : x)) });

  const pickOp = (i: number, key: string) => setCond(i, { op: key.replace('!', '') as UiCond['op'], negate: key.startsWith('!') || undefined });
  const addAct = (type: string) => {
    if (!f) return;
    const a: RuleAction = type === 'add_label' || type === 'remove_label' ? { type, label: '' }
      : type === 'move' ? { type, container: 'feed' } : type === 'delete_after' ? { type, days: 30 }
      : ({ type } as RuleAction);
    set({ acts: [...f.acts, a] });
    setAdding(false);
  };

  const save = async () => {
    if (!rule || !checked?.ok || busy) return;
    setBusy(true); setErr('');
    try {
      await api.rules.update(rule.id, checked.input);
      invalidate('rules');
      haptics.success();
      onClose();
    } catch { haptics.warning(); setErr('Could not save. Try again.'); } finally { setBusy(false); }
  };
  const del = async () => {
    if (!rule || busy) return;
    setBusy(true);
    try {
      await api.rules.del(rule.id);
      invalidate('rules');
      haptics.warning();
      onClose();
    } catch { haptics.warning(); setErr('Could not delete. Try again.'); } finally { setBusy(false); }
  };

  return (
    <Sheet visible={!!rule} onClose={onClose} title="Edit rule">
      {f ? (
        <View style={{ paddingHorizontal: gutter, paddingBottom: 12, gap: 12 }}>
          <Input value={f.name} onChange={(name) => set({ name })} placeholder="Rule name" label="Rule name" />
          <T v="eyebrow" c="mut">When</T>
          <View style={{ flexDirection: 'row', gap: 8 }}>
            <Chip label="All match" selected={f.match === 'all'} onPress={() => set({ match: 'all' })} />
            <Chip label="Any matches" selected={f.match === 'any'} onPress={() => set({ match: 'any' })} />
          </View>
          {f.conds.map((cd, i) => isAdvanced(cd) ? (
            <View key={i} style={{ gap: 2, paddingVertical: 4 }}>
              <T v="row1">{describeCond(cd)}</T>
              <T v="small" c="mut">Pattern condition. Edit on the web.</T>
            </View>
          ) : (
            <View key={i} style={{ gap: 8 }}>
              <View style={{ flexDirection: 'row', flexWrap: 'wrap', gap: 8 }}>
                <Pick title="Field" options={FIELDS} value={cd.field}
                  onPick={(k: UiField) => setCond(i, { field: k, op: k === 'from_domain' ? 'equals' : cd.op, negate: undefined })} />
                <Pick title="Condition" options={cd.field === 'from_domain' ? DOMAIN_OPS : PLAIN_OPS}
                  value={(cd.negate ? '!' : '') + cd.op} onPick={(k) => pickOp(i, k)} />
                <Chip label="Remove" hint="Remove condition" onPress={() => set({ conds: f.conds.filter((_, k) => k !== i) })} />
              </View>
              {cd.field === 'header' ? (
                <Input value={cd.header ?? ''} onChange={(header) => setCond(i, { header })} placeholder="Header name" label="Header name" />
              ) : null}
              {valueless(cd.op) ? null : (
                <Input value={cd.value} onChange={(value) => setCond(i, { value })} placeholder="Value" label={`${opLabel(cd)} value`} />
              )}
              <Hairline />
            </View>
          ))}
          <Chip label="Add condition" onPress={() => set({ conds: [...f.conds, { field: 'from' as RuleField, op: 'contains', value: '' }] })} />
          <T v="eyebrow" c="mut">Then</T>
          {f.acts.map((a, i) => (
            <View key={i} style={{ gap: 8 }}>
              <View style={{ flexDirection: 'row', alignItems: 'center', gap: 8 }}>
                <T v="row1" style={{ flex: 1 }}>{describeAct(a)}</T>
                <Chip label="Remove" hint="Remove action" onPress={() => set({ acts: f.acts.filter((_, k) => k !== i) })} />
              </View>
              {a.type === 'add_label' || a.type === 'remove_label' ? (
                <Input value={a.label} onChange={(label) => setAct(i, { ...a, label })} placeholder="Label" label="Label name" />
              ) : null}
              {a.type === 'move' ? (
                <Pick title="Move to" options={CONTAINERS} value={a.container} onPick={(container) => setAct(i, { ...a, container })} />
              ) : null}
              {a.type === 'delete_after' ? (
                <Input value={String(a.days || '')} keyboardType="numeric" placeholder="Days" label="Days until delete"
                  onChange={(v) => setAct(i, { ...a, days: Math.max(0, parseInt(v.replace(/\D/g, ''), 10) || 0) })} />
              ) : null}
            </View>
          ))}
          {adding ? (
            <View>{ADD.map(([k, l]) => <SheetItem key={k} label={l} onPress={() => addAct(k)} />)}</View>
          ) : <Chip label="Add action" onPress={() => setAdding(true)} />}
          <View style={{ padding: 12, borderRadius: 12, backgroundColor: c.paper2 }} accessibilityLabel="Summary">
            <T v="meta" c="fg2">{sentence(f.match, f.conds, f.acts)}</T>
          </View>
          {!canEdit(f) ? <T v="small" c="mut">Pattern conditions stay as they are; edit them on the web.</T> : null}
          {checked && !checked.ok ? <T v="small" c="warn">{checked.error}</T> : null}
          {err ? <T v="small" c="bad" accessibilityRole="alert">{err}</T> : null}
          <Button kind="accent" wide label={busy ? 'Saving…' : 'Save'} disabled={!checked?.ok || busy} onPress={() => void save()} />
          {confirm ? (
            <View style={{ gap: 8 }}>
              <T v="ui" c="bad" center>Delete for good?</T>
              <View style={{ flexDirection: 'row', gap: 8 }}>
                <Button kind="danger" label="Delete" style={{ flex: 1 }} disabled={busy} onPress={() => void del()} />
                <Button kind="ink" label="Cancel" style={{ flex: 1 }} onPress={() => setConfirm(false)} />
              </View>
            </View>
          ) : <Button kind="danger" wide label="Delete rule" onPress={() => setConfirm(true)} />}
        </View>
      ) : null}
    </Sheet>
  );
}

// The label / project picker sheet: search field, tri-state checklist (checked first), a
// "Create <typed>" row, and Done at the bottom (thumb zone). Done hands back the diff (picker-core).
import { useEffect, useMemo, useState } from 'react';
import { Pressable, ScrollView, StyleSheet, Text, TextInput, View, useWindowDimensions } from 'react-native';
import { usePalette } from '../actions/palette';
import { haptics } from '../actions/haptics';
import { font } from '../theme/tokens';
import { BottomSheet, SheetButton } from './BottomSheet';
import { diff, pickRows, stateOf, toggle, type Check, type PickItem } from './picker-core.ts';

export interface PickerProps {
  open: boolean;
  onClose: () => void;
  title: string;
  /** Names on each selected thread (one list per thread). */
  lists: string[][];
  items: PickItem[];
  onDone: (d: { add: string[]; remove: string[] }) => void;
  placeholder: string;
  createWord: string;
  /** Compose: one choice, picked at once (no Done). */
  single?: boolean;
  /** `Config.dev_label`: hidden like the other app labels. */
  dev?: string;
}

function Box({ state }: { state: Check }) {
  const pal = usePalette();
  const on = state !== 'off';
  return (
    <View style={[s.box, { borderColor: on ? pal.acc : pal.line2, backgroundColor: on ? pal.acc : 'transparent' }]}>
      {state === 'on' ? <View style={[s.tick, { borderColor: pal.onAcc }]} /> : null}
      {state === 'mixed' ? <View style={[s.dash, { backgroundColor: pal.onAcc }]} /> : null}
    </View>
  );
}

export function Picker({ open, onClose, title, lists, items, onDone, placeholder, createWord, single, dev }: PickerProps) {
  const pal = usePalette();
  const { height } = useWindowDimensions();
  const start = useMemo(() => {
    const st: Record<string, Check> = {};
    for (const name of new Set(lists.flat())) st[name] = stateOf(lists, name);
    return st;
  }, [lists]);
  const [state, setState] = useState(start);
  const [q, setQ] = useState('');
  useEffect(() => { if (open) { setState(start); setQ(''); } }, [open, start]);

  const rows = pickRows(items, state, q, dev);
  const flip = (name: string) => {
    haptics.armed();
    if (single) { onDone({ add: [name], remove: [] }); return; }
    setState((cur) => ({ ...cur, [name]: toggle(cur[name] ?? 'off') }));
  };
  const create = (name: string) => { setQ(''); flip(name); };
  const done = () => { haptics.success(); onDone(diff(start, state)); };
  const changed = (() => { const d = diff(start, state); return d.add.length + d.remove.length; })();

  return (
    <BottomSheet open={open} onClose={onClose} title={title}>
      <TextInput value={q} onChangeText={setQ} placeholder={placeholder} placeholderTextColor={pal.mut} accessibilityLabel={placeholder}
        autoCapitalize="none" autoCorrect={false} returnKeyType="done" onSubmitEditing={() => { if (rows.create) create(rows.create); }}
        style={[s.input, { color: pal.fg, borderColor: pal.line2, backgroundColor: pal.pane }]} />
      <ScrollView style={{ maxHeight: height * 0.5 }} keyboardShouldPersistTaps="handled">
        {rows.create ? (
          <Pressable onPress={() => create(rows.create!)} accessibilityRole="button" accessibilityLabel={`${createWord} ${rows.create}`}
            style={({ pressed }) => [s.row, { borderBottomColor: pal.line, backgroundColor: pressed ? pal.pane : 'transparent' }]}>
            <Text style={[s.plus, { color: pal.accText }]}>+</Text>
            <Text style={[s.label, { color: pal.accText }]} numberOfLines={2}>{`${createWord} “${rows.create}”`}</Text>
          </Pressable>
        ) : null}
        {rows.items.map((it) => (
          <Pressable key={it.name} onPress={() => flip(it.name)}
            accessibilityRole={single ? 'radio' : 'checkbox'}
            accessibilityState={single ? { checked: it.state === 'on', selected: it.state === 'on' } : { checked: it.state === 'mixed' ? 'mixed' : it.state === 'on' }}
            accessibilityLabel={it.name}
            style={({ pressed }) => [s.row, { borderBottomColor: pal.line, backgroundColor: pressed ? pal.pane : 'transparent' }]}>
            <Box state={it.state} />
            {it.hue !== undefined ? <View style={[s.dot, { backgroundColor: `hsl(${it.hue}, 45%, 55%)` }]} importantForAccessibility="no" /> : null}
            <Text style={[s.label, { color: pal.fg }]}>{it.name}</Text>
            {it.n ? <Text style={[s.n, { color: pal.mut }]}>{it.n}</Text> : null}
          </Pressable>
        ))}
        {!rows.items.length && !rows.create ? <Text style={[s.empty, { color: pal.mut }]}>Type a name to create one.</Text> : null}
      </ScrollView>
      {single ? null : (
        <View style={s.foot}>
          <SheetButton label={changed ? `Done · ${changed} change${changed > 1 ? 's' : ''}` : 'Done'} onPress={done} primary />
        </View>
      )}
    </BottomSheet>
  );
}

const s = StyleSheet.create({
  input: { fontFamily: font.sans, fontSize: 17, borderWidth: 1, borderRadius: 12, paddingHorizontal: 14, minHeight: 48, marginBottom: 6 },
  row: { flexDirection: 'row', alignItems: 'center', gap: 12, minHeight: 52, paddingVertical: 8, borderBottomWidth: StyleSheet.hairlineWidth },
  box: { width: 22, height: 22, borderRadius: 6, borderWidth: 1.5, alignItems: 'center', justifyContent: 'center' },
  tick: { width: 6, height: 11, borderRightWidth: 2, borderBottomWidth: 2, transform: [{ translateY: -1 }, { rotate: '45deg' }] },
  dash: { width: 10, height: 2, borderRadius: 1 },
  dot: { width: 9, height: 9, borderRadius: 5 },
  label: { flex: 1, fontFamily: font.sansMedium, fontSize: 17 },
  plus: { width: 22, textAlign: 'center', fontFamily: font.sansSemi, fontSize: 20 },
  n: { fontFamily: font.sans, fontSize: 14, fontVariant: ['tabular-nums'] },
  empty: { fontFamily: font.sans, fontSize: 15, paddingVertical: 16 },
  foot: { flexDirection: 'row', marginTop: 14 },
});

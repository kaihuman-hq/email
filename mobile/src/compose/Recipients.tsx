// Chip field for To / Cc: typing , ; Enter or a space after an address makes a chip; suggestions below.
import { useEffect, useRef, useState } from 'react';
import { Pressable, StyleSheet, Text, TextInput, View } from 'react-native';
import { useApi } from '../api/client';
import type { Suggestion } from '../api/types';
import { usePalette } from '../actions/palette';
import { font, space } from '../theme/tokens';
import { splitAddrs, validAddr, bareAddr } from './draft-core.ts';

interface Props { label: string; value: string[]; onChange: (v: string[]) => void; autoFocus?: boolean }

export function Recipients({ label, value, onChange, autoFocus }: Props) {
  const p = usePalette();
  const api = useApi();
  const [text, setText] = useState('');
  const [sugg, setSugg] = useState<Suggestion[]>([]);
  const seq = useRef(0);

  useEffect(() => {
    const q = text.trim();
    if (q.length < 2) { setSugg([]); return; }
    const mine = ++seq.current;
    const t = setTimeout(() => {
      api.suggest(q).then((r) => { if (mine === seq.current) setSugg(r.filter((s) => !value.some((v) => bareAddr(v) === s.addr.toLowerCase())).slice(0, 5)); }).catch(() => {});
    }, 200);
    return () => clearTimeout(t);
  }, [text, api, value]);

  const commit = (raw: string) => {
    const add = splitAddrs(raw).filter((a) => !value.some((v) => bareAddr(v) === bareAddr(a)));
    if (add.length) onChange([...value, ...add]);
    setText('');
  };
  const onText = (s: string) => {
    if (/[,;\n]/.test(s) || (/@\S+\.\S+\s$/.test(s))) commit(s);
    else setText(s);
  };

  return (
    <View>
      <View style={[st.row, { borderBottomColor: p.line }]}>
        <Text style={[st.label, { color: p.mut }]}>{label}</Text>
        <View style={st.chips}>
          {value.map((a) => (
            <Pressable key={a} accessibilityLabel={`Remove ${a}`} onPress={() => onChange(value.filter((x) => x !== a))}
              style={[st.chip, { backgroundColor: validAddr(a) ? p.accSub : p.warnBg }]}>
              <Text style={[st.chipText, { color: validAddr(a) ? p.accText : p.bad }]} numberOfLines={1}>{a.replace(/<.*>/, '').trim() || a}</Text>
            </Pressable>
          ))}
          <TextInput
            value={text} onChangeText={onText} autoFocus={autoFocus} accessibilityLabel={label}
            autoCapitalize="none" autoCorrect={false} keyboardType="email-address" blurOnSubmit={false}
            onSubmitEditing={() => commit(text)} onBlur={() => text.trim() && commit(text)}
            onKeyPress={(e) => { if (e.nativeEvent.key === 'Backspace' && !text && value.length) onChange(value.slice(0, -1)); }}
            placeholderTextColor={p.mut} style={[st.input, { color: p.fg }]}
          />
        </View>
      </View>
      {sugg.map((s) => (
        <Pressable key={s.addr} accessibilityLabel={`Add ${s.addr}`} onPress={() => { commit(s.name ? `"${s.name.replace(/"/g, '')}" <${s.addr}>` : s.addr); setSugg([]); }}
          style={[st.sugg, { borderBottomColor: p.line }]}>
          <Text style={[st.sName, { color: p.fg }]} numberOfLines={1}>{s.name || s.addr}</Text>
          {s.name ? <Text style={[st.sAddr, { color: p.mut }]} numberOfLines={1}>{s.addr}</Text> : null}
        </Pressable>
      ))}
    </View>
  );
}

const st = StyleSheet.create({
  row: { flexDirection: 'row', alignItems: 'flex-start', paddingHorizontal: space.l, paddingVertical: space.s, borderBottomWidth: StyleSheet.hairlineWidth, minHeight: 44 },
  label: { fontFamily: font.sans, fontSize: 14, width: 58, paddingTop: 8 },
  chips: { flex: 1, flexDirection: 'row', flexWrap: 'wrap', gap: 6, alignItems: 'center' },
  chip: { paddingHorizontal: 10, paddingVertical: 5, borderRadius: 999, maxWidth: '100%' },
  chipText: { fontFamily: font.sansMedium, fontSize: 14 },
  input: { fontFamily: font.sans, fontSize: 16, minWidth: 120, flexGrow: 1, paddingVertical: 6 },
  sugg: { paddingHorizontal: space.l, paddingVertical: space.m, paddingLeft: space.l + 44, borderBottomWidth: StyleSheet.hairlineWidth },
  sName: { fontFamily: font.sansMedium, fontSize: 15 },
  sAddr: { fontFamily: font.sans, fontSize: 13 },
});

// Search: focused field, recent searches, debounced results with <mark> highlights, paging by cursor.
import { useCallback, useEffect, useRef, useState } from 'react';
import { FlatList, Pressable, StyleSheet, Text, TextInput, View } from 'react-native';
import { router } from 'expo-router';
import AsyncStorage from '@react-native-async-storage/async-storage';
import { useSafeAreaInsets } from 'react-native-safe-area-context';
import { useApi } from '../src/api/client';
import type { Thread } from '../src/api/types';
import { usePalette } from '../src/actions/palette';
import { font, space } from '../src/theme/tokens';
import { add } from '../src/search/recent-core.ts';
import { parseMarks } from '../src/search/mark-core.ts';

const KEY = 'search:recent';
const DAY = ['Sun', 'Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat'];
const when = (at: number) => { const d = new Date(at * 1000); return Date.now() - d.getTime() < 6 * 864e5 ? DAY[d.getDay()]! : `${d.getDate()}.${d.getMonth() + 1}.`; };

export default function SearchScreen() {
  const p = usePalette();
  const api = useApi();
  const ins = useSafeAreaInsets();
  const [q, setQ] = useState('');
  const [recent, setRecent] = useState<string[]>([]);
  const [rows, setRows] = useState<Thread[]>([]);
  const [next, setNext] = useState<string | null>(null);
  const [dym, setDym] = useState<string | undefined>();
  const [notice, setNotice] = useState<string | undefined>();
  const [done, setDone] = useState(false);
  const seq = useRef(0);
  const loadingMore = useRef(false);

  useEffect(() => { AsyncStorage.getItem(KEY).then((s) => { if (s) setRecent(JSON.parse(s) as string[]); }).catch(() => {}); }, []);
  const remember = useCallback((term: string) => {
    setRecent((r) => { const n = add(r, term); AsyncStorage.setItem(KEY, JSON.stringify(n)).catch(() => {}); return n; });
  }, []);

  useEffect(() => {
    const term = q.trim();
    const mine = ++seq.current;
    if (!term) { setRows([]); setNext(null); setDym(undefined); setNotice(undefined); setDone(false); return; }
    const t = setTimeout(() => {
      api.search(term).then((r) => {
        if (mine !== seq.current) return;
        setRows(r.items); setNext(r.next); setDym(r.did_you_mean); setNotice(r.notice); setDone(true);
        if (r.items.length) remember(term);
      }).catch(() => { if (mine === seq.current) { setRows([]); setNotice('Search failed. Check your connection.'); setDone(true); } });
    }, 250);
    return () => clearTimeout(t);
  }, [q, api, remember]);

  const more = () => {
    if (!next || loadingMore.current) return;
    loadingMore.current = true;
    const mine = seq.current;
    api.search(q.trim(), next).then((r) => {
      if (mine !== seq.current) return;
      setRows((cur) => { const seen = new Set(cur.map((x) => x.id)); return [...cur, ...r.items.filter((x) => !seen.has(x.id))]; });
      setNext(r.next);
    }).catch(() => {}).finally(() => { loadingMore.current = false; });
  };

  const row = ({ item }: { item: Thread }) => (
    <Pressable accessibilityRole="button" accessibilityLabel={`${item.from.name || item.from.addr}, ${item.subject}`} onPress={() => router.push(`/thread/${item.id}` as never)}
      style={[st.row, { borderBottomColor: p.line }]}>
      <View style={st.top}>
        <Text style={[st.from, { color: p.fg, fontFamily: item.unread ? font.sansSemi : font.sansMedium }]} numberOfLines={1}>{item.from.name || item.from.addr}</Text>
        <Text style={[st.time, { color: p.mut }]}>{when(item.at)}</Text>
      </View>
      <Text style={[st.subject, { color: p.fg2 }]} numberOfLines={1}>{item.subject}</Text>
      <Text style={[st.excerpt, { color: p.mut }]} numberOfLines={2}>
        {parseMarks(item.excerpt ?? item.snippet).map((x, i) => x.mark
          ? <Text key={i} style={{ color: p.accText, backgroundColor: p.accSub, fontFamily: font.sansSemi }}>{x.text}</Text>
          : x.text)}
      </Text>
    </Pressable>
  );

  const head = (
    <View>
      {notice ? <Text style={[st.note, { color: p.mut }]}>{notice}</Text> : null}
      {dym ? (
        <Pressable accessibilityRole="button" accessibilityLabel={`Search ${dym} instead`} onPress={() => setQ(dym)}>
          <Text style={[st.note, { color: p.mut }]}>Did you mean <Text style={{ color: p.accText, fontFamily: font.sansSemi }}>{dym}</Text>?</Text>
        </Pressable>
      ) : null}
    </View>
  );

  return (
    <View style={[st.fill, { backgroundColor: p.bg, paddingTop: ins.top + space.s }]}>
      <View style={st.bar}>
        <TextInput value={q} onChangeText={setQ} autoFocus placeholder="Search mail" accessibilityLabel="Search mail" placeholderTextColor={p.mut}
          autoCapitalize="none" autoCorrect={false} returnKeyType="search" clearButtonMode="while-editing"
          style={[st.input, { color: p.fg, backgroundColor: p.card, borderColor: p.line2 }]} />
        <Pressable accessibilityRole="button" accessibilityLabel="Close search" onPress={() => router.back()} style={st.close}>
          <Text style={[st.closeText, { color: p.accText }]}>Close</Text>
        </Pressable>
      </View>
      {!q.trim() ? (
        <View>
          {recent.length ? <Text style={[st.cap, { color: p.mut }]}>Recent</Text>
            : <Text style={[st.cap, { color: p.mut, textTransform: 'none', letterSpacing: 0 }]}>Search by sender, subject or words. Try from:maya or has:attachment.</Text>}
          {recent.map((r) => (
            <Pressable key={r} accessibilityRole="button" accessibilityLabel={`Search ${r}`} onPress={() => setQ(r)} style={[st.recent, { borderBottomColor: p.line }]}>
              <Text style={[st.recentText, { color: p.fg2 }]}>{r}</Text>
            </Pressable>
          ))}
        </View>
      ) : (
        <FlatList
          data={rows} keyExtractor={(t) => t.id} renderItem={row} ListHeaderComponent={head} keyboardShouldPersistTaps="handled"
          onEndReached={more} onEndReachedThreshold={0.6} contentContainerStyle={{ paddingBottom: ins.bottom + space.xl }}
          ListEmptyComponent={done ? <Text style={[st.empty, { color: p.mut }]}>No mail matches.</Text> : undefined}
        />
      )}
    </View>
  );
}

const st = StyleSheet.create({
  fill: { flex: 1 },
  bar: { flexDirection: 'row', alignItems: 'center', gap: space.s, paddingHorizontal: space.l, paddingBottom: space.s },
  input: { flex: 1, minHeight: 44, borderRadius: 999, borderWidth: 1, paddingHorizontal: space.l, fontFamily: font.sans, fontSize: 16 },
  close: { minHeight: 44, justifyContent: 'center', paddingHorizontal: space.xs },
  closeText: { fontFamily: font.sansMedium, fontSize: 16 },
  cap: { fontFamily: font.sansMedium, fontSize: 12, letterSpacing: 0.6, textTransform: 'uppercase', paddingHorizontal: space.l, paddingVertical: space.s },
  recent: { paddingHorizontal: space.l, minHeight: 48, justifyContent: 'center', borderBottomWidth: StyleSheet.hairlineWidth },
  recentText: { fontFamily: font.sans, fontSize: 16 },
  row: { paddingHorizontal: space.l, paddingVertical: space.m, borderBottomWidth: StyleSheet.hairlineWidth, gap: 2 },
  top: { flexDirection: 'row', justifyContent: 'space-between', gap: space.m },
  from: { flex: 1, fontSize: 15 },
  time: { fontFamily: font.sans, fontSize: 13 },
  subject: { fontFamily: font.sansMedium, fontSize: 15 },
  excerpt: { fontFamily: font.sans, fontSize: 14, lineHeight: 20 },
  note: { fontFamily: font.sans, fontSize: 14, paddingHorizontal: space.l, paddingVertical: space.s },
  empty: { fontFamily: font.serif, fontSize: 22, textAlign: 'center', paddingTop: space.xxl },
});

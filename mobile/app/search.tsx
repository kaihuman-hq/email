// Search: focused field, recent searches, debounced results with <mark> highlights, paging by cursor.
import { useCallback, useEffect, useRef, useState } from 'react';
import { FlatList, Pressable, StyleSheet, Text, TextInput, View } from 'react-native';
import { router, useLocalSearchParams } from 'expo-router';
import { goBack } from '../src/nav/back';
import AsyncStorage from '@react-native-async-storage/async-storage';
import { useSafeAreaInsets } from 'react-native-safe-area-context';
import { useApi } from '../src/api/client';
import type { Thread } from '../src/api/types';
import { gutter, lift, useTheme } from '../src/theme';
import { font, space } from '../src/theme/tokens';
import { rowTime } from '../src/time-core';
import { Avatar } from '../src/ui/Avatar';
import { tzo, useNow } from '../src/ui/clock';
import { UnreadMark } from '../src/ui/Row';
import { T } from '../src/ui/T';
import { add } from '../src/search/recent-core.ts';
import { SelectHead } from '../src/select/SelectHead';
import { useSelection } from '../src/select/useSelection';
import { Icon } from '../src/ui/Icon';
import { parseMarks } from '../src/search/mark-core.ts';

const KEY = 'search:recent';

export default function SearchScreen() {
  const { c: p } = useTheme();
  const now = useNow();
  const api = useApi();
  const ins = useSafeAreaInsets();
  const init = useLocalSearchParams<{ q?: string }>();
  const [q, setQ] = useState(typeof init.q === 'string' ? init.q : '');
  const [gmailBusy, setGmailBusy] = useState(false);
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
    setGmailBusy(false);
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

  const gmail = async () => {
    const term = q.trim();
    const mine = seq.current;
    setGmailBusy(true);
    try {
      const r = await api.searchGmail(term);
      if (mine !== seq.current) return;
      setRows(r.items); setNext(null); setNotice(r.notice ?? (r.items.length ? 'From Gmail' : 'Gmail has nothing more for this search.'));
    } catch {
      if (mine === seq.current) setNotice('Gmail search failed. Try again.');
    } finally { setGmailBusy(false); }
  };

  const S = useSelection({ view: 'needs-answer', items: rows });
  const row = ({ item }: { item: Thread }) => (
    <Pressable accessibilityRole="button" accessibilityLabel={`${item.from.name || item.from.addr}, ${item.subject}`}
      accessibilityState={S.selecting ? { selected: S.isSel(item.id) } : undefined}
      onPress={() => (S.selecting ? S.pick(item.id) : router.push(`/thread/${item.id}` as never))}
      onLongPress={() => S.pick(item.id)}
      style={({ pressed }) => [st.row, { borderBottomColor: p.line, backgroundColor: pressed || S.isSel(item.id) ? p.paper2 : 'transparent' }]}>
      {item.unread ? <UnreadMark pad={gutter} top={18} /> : null}
      <View style={{ paddingTop: 2 }}>
        {S.isSel(item.id)
          ? <View style={{ width: 36, height: 36, borderRadius: 18, backgroundColor: p.acc, alignItems: 'center', justifyContent: 'center' }}><Icon name="check" color={p.onAcc} size={16} /></View>
          : <Avatar tile={item.from.tile} addr={item.from.addr} name={item.from.name} size={36} />}
      </View>
      <View style={{ flex: 1, gap: 2 }}>
        <View style={st.top}>
          <T v="sender" c={item.unread ? 'fg' : 'fg2'} numberOfLines={1}
            style={{ flex: 1, fontSize: 17, fontFamily: item.unread ? font.serifMedium : font.serif }}>{item.from.name || item.from.addr}</T>
          <T v="time" c="mut">{rowTime(item.at, now, tzo())}</T>
        </View>
        <T v="subject" c={item.unread ? 'fg' : 'fg2'} weight={item.unread ? 'medium' : 'regular'} numberOfLines={1}>{item.subject}</T>
        <Text style={[st.excerpt, { color: p.mut }]} numberOfLines={2}>
          {parseMarks(item.excerpt ?? item.snippet).map((x, i) => x.mark
            ? <Text key={i} style={{ color: p.fg, backgroundColor: p.accSub, fontFamily: font.sansSemi }}>{x.text}</Text>
            : x.text)}
        </Text>
      </View>
    </Pressable>
  );

  const head = (
    <View>
      <SelectHead show={!S.selecting && rows.length > 0} onPress={S.enter} />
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
          style={[st.input, { color: p.fg, backgroundColor: p.card, borderColor: p.edge }, lift(p, 1)]} />
        <Pressable accessibilityRole="button" accessibilityLabel="Close search" onPress={() => goBack()} style={st.close}>
          <Text style={[st.closeText, { color: p.fg2 }]}>Close</Text>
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
          data={rows} extraData={S.sel} keyExtractor={(t) => t.id} renderItem={row} ListHeaderComponent={head} keyboardShouldPersistTaps="handled"
          onEndReached={more} onEndReachedThreshold={0.6} contentContainerStyle={{ paddingBottom: ins.bottom + space.xl + (S.selecting ? 120 : 0) }}
          ListEmptyComponent={done ? (
            <View>
              <Text style={[st.empty, { color: p.mut }]}>No mail matches.</Text>
              <Pressable accessibilityRole="button" accessibilityLabel="Search in Gmail" disabled={gmailBusy} onPress={gmail}
                style={[st.gmail, { borderColor: p.line2, opacity: gmailBusy ? 0.6 : 1 }]}>
                <Text style={[st.closeText, { color: p.accText }]}>{gmailBusy ? 'Searching Gmail…' : 'Search in Gmail'}</Text>
              </Pressable>
            </View>
          ) : undefined}
        />
      )}
      {S.layer}
    </View>
  );
}

const st = StyleSheet.create({
  fill: { flex: 1 },
  bar: { flexDirection: 'row', alignItems: 'center', gap: space.s, paddingHorizontal: space.l, paddingBottom: space.s },
  input: { flex: 1, minHeight: 48, borderRadius: 16, borderWidth: 1, paddingHorizontal: space.l, fontFamily: font.serif, fontSize: 19 },
  close: { minHeight: 44, justifyContent: 'center', paddingHorizontal: space.xs },
  closeText: { fontFamily: font.sansMedium, fontSize: 16 },
  cap: { fontFamily: font.sansMedium, fontSize: 12, letterSpacing: 0.6, textTransform: 'uppercase', paddingHorizontal: space.l, paddingVertical: space.s },
  recent: { paddingHorizontal: space.l, minHeight: 48, justifyContent: 'center', borderBottomWidth: StyleSheet.hairlineWidth },
  recentText: { fontFamily: font.sans, fontSize: 16 },
  row: { flexDirection: 'row', alignItems: 'flex-start', gap: 14, paddingHorizontal: gutter, paddingVertical: 14, borderBottomWidth: StyleSheet.hairlineWidth },
  top: { flexDirection: 'row', alignItems: 'center', gap: space.m },
  excerpt: { fontFamily: font.sans, fontSize: 14, lineHeight: 20 },
  note: { fontFamily: font.sans, fontSize: 14, paddingHorizontal: space.l, paddingVertical: space.s },
  gmail: { alignSelf: 'center', marginTop: space.l, minHeight: 44, justifyContent: 'center', paddingHorizontal: space.l, borderWidth: 1, borderRadius: 999 },
  empty: { fontFamily: font.serifItalic, fontSize: 22, textAlign: 'center', paddingTop: space.xxl },
});

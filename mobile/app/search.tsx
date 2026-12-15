// Search: the dock's field is the live input (focused); top action space = Close + Select; recent
// searches, debounced results with <mark> highlights, paging by cursor.
import { useCallback, useEffect, useRef, useState } from 'react';
import { FlatList, Pressable, StyleSheet, Text, View } from 'react-native';
import { router, useLocalSearchParams } from 'expo-router';
import { goBack } from '../src/nav/back';
import AsyncStorage from '@react-native-async-storage/async-storage';
import { useApi } from '../src/api/client';
import type { Thread } from '../src/api/types';
import { gutter, useTheme } from '../src/theme';
import { font, space } from '../src/theme/tokens';
import { rowTime } from '../src/time-core';
import { Avatar } from '../src/ui/Avatar';
import { rowChips, rowHead } from '../src/ui/dev-core';
import { Chips, Ref } from '../src/ui/RowBits';
import { tzo, useNow } from '../src/ui/clock';
import { UnreadDot } from '../src/ui/Row';
import { T } from '../src/ui/T';
import { add } from '../src/search/recent-core.ts';
import { SelectButton } from '../src/select/SelectButton';
import { Bar } from '../src/ui/Bar';
import { ScreenTitle } from '../src/ui/ScreenTitle';
import { Dock, useDockInset } from '../src/ui/Dock';
import { useSelection } from '../src/select/useSelection';
import { Icon } from '../src/ui/Icon';
import { parseMarks } from '../src/search/mark-core.ts';

const KEY = 'search:recent';

export default function SearchScreen() {
  const { c: p } = useTheme();
  const now = useNow();
  const api = useApi();
  const dock = useDockInset();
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
      <View style={{ paddingTop: 2 }}>
        {S.isSel(item.id)
          ? <View style={{ width: 36, height: 36, borderRadius: 18, backgroundColor: p.acc, alignItems: 'center', justifyContent: 'center' }}><Icon name="check" color={p.onAcc} size={16} /></View>
          : <Avatar tile={item.from.tile} addr={item.from.addr} name={item.from.name} size={36} />}
      </View>
      <View style={{ flex: 1, gap: 2 }}>
        <View style={st.top}>
          {item.unread ? <UnreadDot /> : null}
          <T v="sender" c={item.unread ? 'fg' : 'fg2'} numberOfLines={1}
            style={{ flex: 1, fontSize: 17, fontFamily: item.unread ? font.serifMedium : font.serif }}>{rowHead(item).sender}</T>
          <T v="time" c="mut">{rowTime(item.at, now, tzo())}</T>
        </View>
        <T v="subject" c={item.unread ? 'fg' : 'fg2'} weight={item.unread ? 'medium' : 'regular'} numberOfLines={1}><Ref text={rowHead(item).ref} />{rowHead(item).subject}</T>
        <Text style={[st.excerpt, { color: p.mut }]} numberOfLines={2}>
          {parseMarks(item.excerpt ?? item.snippet).map((x, i) => x.mark
            ? <Text key={i} style={{ color: p.fg, backgroundColor: p.accSub, fontFamily: font.sansSemi }}>{x.text}</Text>
            : x.text)}
        </Text>
        <Chips chips={rowChips(item)} max={3} />
      </View>
    </Pressable>
  );

  const head = (
    <View>
      <ScreenTitle title="Search" />
      {notice ? <Text style={[st.note, { color: p.mut }]}>{notice}</Text> : null}
      {dym ? (
        <Pressable accessibilityRole="button" accessibilityLabel={`Search ${dym} instead`} onPress={() => setQ(dym)}>
          <Text style={[st.note, { color: p.mut }]}>Did you mean <Text style={{ color: p.accText, fontFamily: font.sansSemi }}>{dym}</Text>?</Text>
        </Pressable>
      ) : null}
    </View>
  );

  return (
    <View style={[st.fill, { backgroundColor: p.bg }]}>
      <Bar onBack={() => goBack()} backLabel="Close search" right={!S.selecting && rows.length > 0 ? <SelectButton onPress={S.enter} /> : null} />
      {!q.trim() ? (
        <View>
          <ScreenTitle title="Search" />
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
          onEndReached={more} onEndReachedThreshold={0.6} contentContainerStyle={{ paddingBottom: dock + (S.selecting ? 120 : 0) }}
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
      <Dock active="search" search={{ value: q, onChange: setQ, autoFocus: true }} />
      {S.layer}
    </View>
  );
}

const st = StyleSheet.create({
  fill: { flex: 1 },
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

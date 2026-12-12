// Clear's reader: subject in serif, the from line, older messages folded to one line each (tap
// opens one), the newest message's text. Shows the row's subject / snippet while the doc loads.
import { useCallback, useEffect, useState } from 'react';
import { Pressable, ScrollView, StyleSheet, Text, View } from 'react-native';
import type { Msg, Thread, ThreadDoc } from '../api/types';
import { useApi } from '../api/client';
import { usePalette } from '../actions/palette';
import { font } from '../theme/tokens';

const when = (at: number) =>
  new Date(at * 1000).toLocaleString('en-US', { month: 'short', day: 'numeric', hour: 'numeric', minute: '2-digit' });
const who = (m: Msg) => (m.from.mine ? 'You' : m.from.name || m.from.addr);
const firstLine = (t: string) => t.split('\n').map((l) => l.trim()).find((l) => l && !l.startsWith('>')) ?? '';

export function Reader({ thread, bottomPad = 0 }: { thread: Thread; bottomPad?: number }) {
  const api = useApi();
  const pal = usePalette();
  const [doc, setDoc] = useState<ThreadDoc | null>(null);
  const [failed, setFailed] = useState(false);
  const [openIds, setOpenIds] = useState<Set<string>>(new Set());

  const load = useCallback(() => {
    setFailed(false);
    api.thread(thread.id).then(setDoc, () => setFailed(true));
  }, [api, thread.id]);
  useEffect(load, [load]);

  const msgs = doc?.messages ?? [];
  const newest = msgs[msgs.length - 1];
  const older = msgs.slice(0, -1);
  const toggle = (id: string) => setOpenIds((s) => { const n = new Set(s); if (n.has(id)) n.delete(id); else n.add(id); return n; });

  return (
    <ScrollView style={s.flex} contentContainerStyle={[s.pad, { paddingBottom: 24 + bottomPad }]}>
      <Text style={[s.subject, { color: pal.fg }]} accessibilityRole="header">{thread.subject || '(no subject)'}</Text>
      <Text style={[s.from, { color: pal.mut }]}>
        {(newest ? who(newest) : thread.from.name || thread.from.addr) + ' · ' + when(newest?.at ?? thread.at)}
        {thread.n > 1 ? ` · ${thread.n} messages` : ''}
      </Text>
      {older.map((m) => {
        const open = openIds.has(m.id);
        return (
          <Pressable
            key={m.id}
            onPress={() => toggle(m.id)}
            accessibilityRole="button"
            accessibilityState={{ expanded: open }}
            accessibilityLabel={`${who(m)}, ${when(m.at)}`}
            style={[s.fold, { borderBottomColor: pal.line }]}
          >
            <Text style={[s.foldHead, { color: pal.fg2 }]} numberOfLines={open ? undefined : 1}>
              <Text style={{ fontFamily: font.sansMedium }}>{who(m)}</Text>
              {open ? `  ${when(m.at)}` : `  ${firstLine(m.text)}`}
            </Text>
            {open ? <Text style={[s.text, { color: pal.fg }]} selectable>{m.text}</Text> : null}
          </Pressable>
        );
      })}
      {newest ? (
        <View style={s.newest}>
          {older.length ? <Text style={[s.newestWho, { color: pal.fg2 }]}>{who(newest)} · {when(newest.at)}</Text> : null}
          <Text style={[s.text, { color: pal.fg }]} selectable>{newest.text}</Text>
        </View>
      ) : failed ? (
        <Pressable onPress={load} accessibilityRole="button" accessibilityLabel="Retry loading this mail" style={s.newest}>
          <Text style={[s.text, { color: pal.mut }]}>Couldn't load this mail. <Text style={{ color: pal.accText }}>Retry</Text></Text>
        </Pressable>
      ) : (
        <Text style={[s.text, s.newest, { color: pal.mut }]}>{thread.snippet}</Text>
      )}
    </ScrollView>
  );
}

const s = StyleSheet.create({
  flex: { flex: 1 },
  pad: { paddingHorizontal: 20, paddingTop: 8 },
  subject: { fontFamily: font.serif, fontSize: 28, lineHeight: 34 },
  from: { fontFamily: font.sans, fontSize: 14, marginTop: 8, marginBottom: 12 },
  fold: { paddingVertical: 12, borderBottomWidth: StyleSheet.hairlineWidth },
  foldHead: { fontFamily: font.sans, fontSize: 15 },
  newest: { marginTop: 16 },
  newestWho: { fontFamily: font.sansMedium, fontSize: 14, marginBottom: 8 },
  text: { fontFamily: font.sans, fontSize: 17, lineHeight: 25 },
});

// Clear's reader: one sheet of paper on the desk. Serif subject, the from line, then the thread as
// letters (Letters.tsx: newest / unread open, older ones on a rail or a "N earlier" stack edge).
// Shows the row's subject / snippet while the doc loads.
import { useCallback, useEffect, useState } from 'react';
import { Pressable, ScrollView, StyleSheet, View } from 'react-native';
import type { Thread, ThreadDoc } from '../api/types';
import { useApi } from '../api/client';
import { gutter } from '../theme';
import { T } from '../ui/T';
import { Letters } from './Letters';

const when = (at: number) =>
  new Date(at * 1000).toLocaleString('en-GB', { day: 'numeric', month: 'short', hour: '2-digit', minute: '2-digit', hour12: false });

export function Reader({ thread, bottomPad = 0 }: { thread: Thread; bottomPad?: number }) {
  const api = useApi();
  const [doc, setDoc] = useState<ThreadDoc | null>(null);
  const [failed, setFailed] = useState(false);

  const load = useCallback(() => {
    setFailed(false);
    api.thread(thread.id).then(setDoc, () => setFailed(true));
  }, [api, thread.id]);
  useEffect(load, [load]);

  const from = thread.from.mine ? 'You' : thread.from.name || thread.from.addr;
  return (
    <ScrollView style={s.flex} contentContainerStyle={{ paddingBottom: 24 + bottomPad }}>
      <View style={s.head}>
        <T v="title" accessibilityRole="header">{thread.subject || '(no subject)'}</T>
        <T v="meta" c="mut">{`${from}  ·  ${when(thread.at)}${thread.n > 1 ? `  ·  ${thread.n} messages` : ''}`}</T>
      </View>
      {doc ? (
        <Letters key={thread.id} messages={doc.messages} />
      ) : failed ? (
        <Pressable onPress={load} accessibilityRole="button" accessibilityLabel="Retry loading this mail" style={s.pad}>
          <T v="body" c="mut">Couldn't load this mail. <T v="body" c="accText">Retry</T></T>
        </Pressable>
      ) : (
        <View style={s.pad}><T v="body" c="mut">{thread.snippet}</T></View>
      )}
    </ScrollView>
  );
}

const s = StyleSheet.create({
  flex: { flex: 1 },
  head: { paddingHorizontal: gutter, paddingTop: 22, paddingBottom: 4, gap: 8 },
  pad: { paddingHorizontal: gutter, paddingTop: 18 },
});

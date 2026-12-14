// Outbox: failed sends, scheduled sends, sent-but-not-filed, and local drafts.
import { useState } from 'react';
import { Pressable, RefreshControl, ScrollView, View } from 'react-native';
import { router } from 'expo-router';
import { useQuery } from '@tanstack/react-query';
import type { Failed, Scheduled, Unfiled } from '../src/api/types';
import { useApi } from '../src/api/client';
import { haptics } from '../src/actions/haptics';
import { invalidate, useOutbox } from '../src/data/queries';
import { fromServer, toServer, type Form } from '../src/compose/draft-core';
import { goBack } from '../src/nav/back';
import { sections, toLine } from '../src/outbox/outbox-core';
import { gutter, useTheme } from '../src/theme';
import { Bar } from '../src/ui/Bar';
import { Button } from '../src/ui/Button';
import { Empty } from '../src/ui/Empty';
import { Hairline } from '../src/ui/Hairline';
import { T } from '../src/ui/T';

interface DraftRow { key: string; subject: string }
const when = (s: number) => new Date(s * 1000).toLocaleString([], { weekday: 'short', day: 'numeric', month: 'short', hour: '2-digit', minute: '2-digit' });

function useDrafts() {
  const api = useApi();
  return useQuery({
    queryKey: ['outbox', 'drafts'],
    queryFn: async (): Promise<DraftRow[]> => {
      const l = (api as unknown as { drafts?: { list?: () => Promise<unknown> } }).drafts?.list;
      if (l) {
        const r = (await l.call((api as unknown as { drafts: object }).drafts)) as { items?: unknown[] } | unknown[];
        const arr = (Array.isArray(r) ? r : r.items ?? []) as { key: string; subject?: string }[];
        return arr.map((d) => ({ key: d.key, subject: d.subject ?? '' }));
      }
      const d = await api.draft.get('new').catch(() => null);
      if (!d) return [];
      const f = fromServer(d as { body?: unknown; fields?: unknown }, { to: [], cc: [], bcc: [], subject: '', body: '', mode: 'new', from: '', uploads: [] });
      return f.subject || f.body.trim() || f.to.length ? [{ key: 'new', subject: f.subject }] : [];
    },
  });
}

function Act({ label, kind, disabled, on }: { label: string; kind?: 'ink' | 'danger' | 'plain'; disabled?: boolean; on: () => void }) {
  return <Button label={label} kind={kind ?? 'ink'} disabled={disabled} onPress={on} style={{ flex: 1 }} />;
}
function Line({ children }: { children: React.ReactNode }) {
  return <View style={{ paddingHorizontal: gutter, paddingVertical: 12, gap: 6 }}>{children}</View>;
}
function Heading({ text }: { text: string }) {
  return <T v="eyebrow" c="mut" accessibilityRole="header" style={{ paddingHorizontal: gutter, paddingTop: 22, paddingBottom: 4 }}>{text}</T>;
}

export default function Outbox() {
  const api = useApi();
  const { c } = useTheme();
  const ob = useOutbox();
  const drafts = useDrafts();
  const [busy, setBusy] = useState<string | null>(null);
  const [confirm, setConfirm] = useState<string | null>(null);
  const [replace, setReplace] = useState<{ id: string; x: Failed } | null>(null);
  const secs = ob.data ? sections(ob.data) : [];
  const dl = drafts.data ?? [];

  const run = async (id: string, f: () => Promise<void>) => {
    setBusy(id);
    try { await f(); haptics.success(); } catch { haptics.warning(); }
    setBusy(null);
    invalidate('outbox');
  };
  // Prefill of a failed send -> draft. `resend_of` cannot be carried: compose (another WP) does not
  // pass it on, so a resent message does not link back to the failed row.
  const resend = (x: Failed, force = false) => run(x.id, async () => {
    const r = await api.outbox.resend(x.id);
    const mode = r.mode === 'reply_all' ? 'reply_all' : r.mode === 'reply' ? 'reply' : 'new';
    const form: Form = {
      to: r.to ?? [], cc: r.cc ?? [], bcc: r.bcc ?? [], subject: r.subject ?? '', body: r.body ?? '', mode, from: r.from ?? '',
      uploads: ((r.uploads ?? []) as (string | { id: string })[]).map((u) => (typeof u === 'string' ? u : u.id)),
    };
    const key = r.thread ? r.thread : 'new';
    if (key === 'new' && !force) {
      const d = await api.draft.get('new').catch(() => null);
      const f = d ? fromServer(d as { body?: unknown; fields?: unknown }, { to: [], cc: [], bcc: [], subject: '', body: '', mode: 'new', from: '', uploads: [] }) : null;
      if (f && (f.subject || f.body.trim() || f.to.length)) { setReplace({ id: x.id, x }); return; }
    }
    await api.draft.put(key, toServer(form, (Date.now() / 1000) | 0));
    router.push((key === 'new' ? '/compose' : `/compose?thread=${encodeURIComponent(key)}&mode=${mode}`) as never);
  });
  const openDraft = (d: DraftRow) => router.push((d.key === 'new' ? '/compose' : `/compose?thread=${encodeURIComponent(d.key)}`) as never);
  const refresh = () => { void ob.refetch(); void drafts.refetch(); };

  const empty = ob.data && !secs.length && !dl.length;

  return (
    <View style={{ flex: 1, backgroundColor: c.bg }}>
      <Bar onBack={() => goBack('/today')} title={<T v="ui" weight="semi" accessibilityRole="header">Outbox</T>} />
      <ScrollView refreshControl={<RefreshControl refreshing={ob.isRefetching} onRefresh={refresh} />} contentContainerStyle={{ paddingBottom: 40 }}>
        {empty ? <Empty title="Nothing waiting to go out." /> : null}
        {secs.map((s) => (
          <View key={s.key}>
            <Heading text={s.title} />
            {(s.items as (Failed | Scheduled | Unfiled)[]).map((x, i) => (
              <View key={x.id}>
                {i > 0 ? <Hairline inset={gutter} right={gutter} /> : null}
                <Line>
                  <T v="row1" weight="medium" numberOfLines={1}>{x.subject || '(no subject)'}</T>
                  {s.key === 'failed' ? <>
                    <T v="meta" c="mut" numberOfLines={1}>To {toLine((x as Failed).to)}</T>
                    <T v="meta" c="bad">{(x as Failed).error}</T>
                    {replace?.id === x.id ? (
                      <View style={{ gap: 8 }}>
                        <T v="ui" c="bad">Replace your unsent new message?</T>
                        <View style={{ flexDirection: 'row', gap: 8 }}>
                          <Act disabled={busy === x.id} label="Replace" kind="danger" on={() => { setReplace(null); void resend(x as Failed, true); }} />
                          <Act disabled={busy === x.id} label="Cancel" on={() => setReplace(null)} />
                        </View>
                      </View>
                    ) : confirm === x.id ? (
                      <View style={{ gap: 8 }}>
                        <T v="ui" c="bad">Discard this message for good?</T>
                        <View style={{ flexDirection: 'row', gap: 8 }}>
                          <Act disabled={busy === x.id} label="Discard" kind="danger" on={() => { setConfirm(null); haptics.warning(); void run(x.id, () => api.outbox.discard(x.id)); }} />
                          <Act disabled={busy === x.id} label="Cancel" on={() => setConfirm(null)} />
                        </View>
                      </View>
                    ) : (
                      <View style={{ flexDirection: 'row', gap: 8 }}>
                        <Act disabled={busy === x.id} label="Edit and resend" on={() => void resend(x as Failed)} />
                        <Act disabled={busy === x.id} label="Discard" kind="danger" on={() => setConfirm(x.id)} />
                      </View>
                    )}
                  </> : null}
                  {s.key === 'scheduled' ? <>
                    <T v="meta" c="mut" numberOfLines={1}>To {toLine((x as Scheduled).to)} · {when((x as Scheduled).send_at)}</T>
                    <View style={{ flexDirection: 'row', gap: 8 }}>
                      <Act disabled={busy === x.id} label="Send now" on={() => void run(x.id, () => api.outbox.sendNow(x.id))} />
                      <Act disabled={busy === x.id} label="Cancel" kind="danger" on={() => void run(x.id, () => api.cancelSend(x.id))} />
                    </View>
                  </> : null}
                  {s.key === 'unfiled' ? <>
                    {(x as Unfiled).error ? <T v="meta" c="mut">{(x as Unfiled).error}</T> : null}
                    <Act disabled={busy === x.id} label="Retry" on={() => void run(x.id, async () => {
                      const r = await api.outbox.refile(x.id);
                      if (!r.filed) throw new Error('not filed');
                    })} />
                  </> : null}
                </Line>
              </View>
            ))}
          </View>
        ))}
        {dl.length ? (
          <View>
            <Heading text="Drafts" />
            {dl.map((d, i) => (
              <View key={d.key}>
                {i > 0 ? <Hairline inset={gutter} right={gutter} /> : null}
                <Pressable onPress={() => openDraft(d)} accessibilityRole="button" accessibilityLabel={`Draft ${d.subject || 'New message'}`}
                  style={({ pressed }) => ({ minHeight: 56, paddingHorizontal: gutter, justifyContent: 'center', backgroundColor: pressed ? c.line : 'transparent' })}>
                  <T v="row1" weight="medium" numberOfLines={1}>{d.key === 'new' ? 'New message' : d.subject || 'Reply'}</T>
                  {d.key === 'new' && d.subject ? <T v="meta" c="mut" numberOfLines={1}>{d.subject}</T> : null}
                </Pressable>
              </View>
            ))}
          </View>
        ) : null}
      </ScrollView>
    </View>
  );
}

// Outbox: failed sends, scheduled sends, sent-but-not-filed, and local drafts.
import { useState } from 'react';
import { Pressable, RefreshControl, ScrollView, View } from 'react-native';
import { router } from 'expo-router';
import { useQuery } from '@tanstack/react-query';
import type { DraftListed, Failed, Scheduled, Unfiled } from '../src/api/types';
import { useApi } from '../src/api/client';
import { haptics } from '../src/actions/haptics';
import { invalidate, useOutbox } from '../src/data/queries';
import { goBack } from '../src/nav/back';
import { draftRoute, resendRoute, sections, toLine } from '../src/outbox/outbox-core';
import { gutter, useTheme } from '../src/theme';
import { Bar } from '../src/ui/Bar';
import { ScreenTitle } from '../src/ui/ScreenTitle';
import { Button } from '../src/ui/Button';
import { Empty } from '../src/ui/Empty';
import { Hairline } from '../src/ui/Hairline';
import { T } from '../src/ui/T';

const when = (s: number) => new Date(s * 1000).toLocaleString([], { weekday: 'short', day: 'numeric', month: 'short', hour: '2-digit', minute: '2-digit' });

function useDrafts() {
  const api = useApi();
  return useQuery({ queryKey: ['outbox', 'drafts'], queryFn: () => api.drafts.list() });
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
  const secs = ob.data ? sections(ob.data) : [];
  const dl = drafts.data ?? [];

  const run = async (id: string, f: () => Promise<void>) => {
    setBusy(id);
    try { await f(); haptics.success(); } catch { haptics.warning(); }
    setBusy(null);
    invalidate('outbox', 'home');
  };
  // Compose loads the prefill (`GET /outbox/{id}/resend`) and sends with `resend_of`, so the
  // failed row's files go along and an undo puts the row back.
  const resend = (x: Failed) => router.push(resendRoute(x.id) as never);
  const openDraft = (d: DraftListed) => router.push(draftRoute(d.key) as never);
  const refresh = () => { void ob.refetch(); void drafts.refetch(); };

  const empty = ob.data && !secs.length && !dl.length;

  return (
    <View style={{ flex: 1, backgroundColor: c.bg }}>
      <Bar onBack={() => goBack('/today')} />
      <ScrollView refreshControl={<RefreshControl refreshing={ob.isRefetching} onRefresh={refresh} />} contentContainerStyle={{ paddingBottom: 40 }}>
        <ScreenTitle title="Outbox" />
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
                    {confirm === x.id ? (
                      <View style={{ gap: 8 }}>
                        <T v="ui" c="bad">Discard this message for good?</T>
                        <View style={{ flexDirection: 'row', gap: 8 }}>
                          <Act disabled={busy === x.id} label="Discard" kind="danger" on={() => { setConfirm(null); haptics.warning(); void run(x.id, () => api.outbox.discard(x.id)); }} />
                          <Act disabled={busy === x.id} label="Cancel" on={() => setConfirm(null)} />
                        </View>
                      </View>
                    ) : (
                      <View style={{ flexDirection: 'row', gap: 8 }}>
                        <Act disabled={busy === x.id} label="Edit and resend" on={() => resend(x as Failed)} />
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
                <Pressable onPress={() => openDraft(d)} accessibilityRole="button" accessibilityLabel={`Draft ${d.subject || 'New message'}${d.to ? `, to ${d.to}` : ''}`}
                  style={({ pressed }) => ({ minHeight: 56, paddingHorizontal: gutter, justifyContent: 'center', backgroundColor: pressed ? c.line : 'transparent' })}>
                  <T v="row1" weight="medium" numberOfLines={1}>{d.subject || 'New message'}</T>
                  {d.to ? <T v="meta" c="mut" numberOfLines={1}>To {d.to}</T> : null}
                </Pressable>
              </View>
            ))}
          </View>
        ) : null}
      </ScrollView>
    </View>
  );
}

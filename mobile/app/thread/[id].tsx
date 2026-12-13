// Thread: serif subject, sender line, marks; then the messages as letters (src/clear/Letters.tsx):
// newest and unread ones open, older read ones quiet lines on a rail, a long run a "N earlier" stack.
// Plain text is native; HTML mail shows its text first with "Show original" (newsletters open the
// original at once). Fixed footer: Done · Later · Reply, overflow in a sheet. Marks read after 1 s.
import { useEffect, useMemo, useState } from 'react';
import { Platform, Pressable, ScrollView, StyleSheet, View } from 'react-native';
import Animated from 'react-native-reanimated';
import { useSafeAreaInsets } from 'react-native-safe-area-context';
import { router, useLocalSearchParams } from 'expo-router';
import type { ThreadDoc, View as MailView } from '../../src/api/types';
import { useApi, useMode } from '../../src/api/client';
import { useMarkRead, useThread } from '../../src/data/queries';
import { Chip, Letters, Notice, trackerText } from '../../src/clear/Letters';
import { foldDate } from '../../src/time-core';
import { enter, gutter, useTheme } from '../../src/theme';
import { Bar, IconButton } from '../../src/ui/Bar';
import { Button } from '../../src/ui/Button';
import { Empty } from '../../src/ui/Empty';
import { Hairline } from '../../src/ui/Hairline';
import { HtmlFrame } from '../../src/ui/HtmlFrame';
import { Icon } from '../../src/ui/Icon';
import { Sheet, SheetItem } from '../../src/ui/Sheet';
import { T } from '../../src/ui/T';
import { act, done, later } from '../../src/ui/acts';
import { nowS, tzo } from '../../src/ui/clock';
import { allOk, canLater } from '../../src/ui/acts-core';
import { nextAfter } from '../../src/ui/queue';
import { VIEW_TITLE } from '../../src/ui/views';

const MOVE_TO = ['needs-answer', 'waiting', 'feed', 'paper-trail', 'done'] as const;

function Marks({ doc }: { doc: ThreadDoc }) {
  const t = doc.thread;
  const marks = [VIEW_TITLE[t.container]];
  if (t.state.todo) marks.push('To do');
  if (t.state.aside) marks.push('Set aside');
  if (t.state.muted) marks.push('Muted');
  marks.push(...t.labels);
  return <T v="eyebrow" c="mut">{marks.join('  ·  ')}</T>;
}

export default function ThreadScreen() {
  const { id, view: viewParam } = useLocalSearchParams<{ id: string; view?: string }>();
  const { c, reduceMotion } = useTheme();
  const insets = useSafeAreaInsets();
  const api = useApi();
  const mode = useMode();
  const q = useThread(id);
  const doc = q.data;
  useMarkRead(doc ? id : undefined, !!doc?.thread.unread);

  const last = doc?.messages[doc.messages.length - 1];
  // The demo back end has no HTML documents (htmlUrl = about:blank): stay on the text there.
  // A real server needs a Bearer header, which an iframe cannot send: text only on web there.
  const frameOk = !api.htmlUrl('0', false).startsWith('about:')
    && !(Platform.OS === 'web' && mode?.kind === 'server' && mode.token !== 'mock');
  const [failed, setFailed] = useState(false);
  const [original, setOriginal] = useState<string | null>(null);
  const [images, setImages] = useState(false);
  const [more, setMore] = useState(false);
  const [moving, setMoving] = useState(false);
  useEffect(() => {
    setImages(false);
    setOriginal(frameOk && last && last.has_html && last.show_html ? last.id : null);
  }, [id, last?.id]); // eslint-disable-line react-hooks/exhaustive-deps

  const htmlMsg = useMemo(() => doc?.messages.find((m) => m.id === original), [doc, original]);
  const headers = mode?.kind === 'server' ? { Authorization: `Bearer ${mode.token}` } : undefined;

  const back = () => (router.canGoBack() ? router.back() : router.replace('/list'));
  const advance = () => {
    const next = nextAfter(id);
    if (next) router.replace(`/thread/${next}`);
    else back();
  };
  const reply = (m: 'reply' | 'reply_all') => router.push(`/compose?thread=${id}&mode=${m}`);
  const overflow = async (fn: () => Promise<unknown> | void, leave: boolean) => {
    setMore(false); setMoving(false); setFailed(false);
    const out = await fn();
    if (!leave) return;
    if (allOk(out as Parameters<typeof allOk>[0])) advance();
    else setFailed(true);
  };

  if (!doc) {
    return (
      <View style={{ flex: 1, backgroundColor: c.bg }}>
        <Bar onBack={back} />
        {q.isError ? <Empty title="This mail is out of reach." lines={['It may have moved, or the server is away.']} action="Try again" onAction={() => q.refetch()} /> : null}
      </View>
    );
  }
  const t = doc.thread;

  const title = (
    <Animated.View entering={enter(reduceMotion)} style={{ paddingHorizontal: gutter, paddingTop: 8, paddingBottom: 18, gap: 10 }}>
      <Marks doc={doc} />
      <T v="title" selectable accessibilityRole="header" numberOfLines={htmlMsg ? 2 : undefined}>{t.subject || '(no subject)'}</T>
      <T v="meta" c="mut">
        {`${t.from.mine ? 'You' : t.from.name || t.from.addr}${doc.messages.length > 1 ? `  ·  ${doc.messages.length} messages` : htmlMsg ? `  ·  ${foldDate(htmlMsg.at, nowS(), tzo())}` : ''}`}
      </T>
    </Animated.View>
  );

  return (
    <View style={{ flex: 1, backgroundColor: c.bg }}>
      <Bar onBack={back} right={<IconButton icon="more" label="More actions" onPress={() => setMore(true)} />} />
      {htmlMsg ? (
        <View style={{ flex: 1 }}>
          {title}
          <View style={{ paddingHorizontal: gutter, paddingBottom: 14, gap: 12 }}>
            {htmlMsg.blocked_images && !images
              ? <Notice text="Images are blocked." action="Load images" onPress={() => setImages(true)} />
              : null}
            <View style={{ flexDirection: 'row', flexWrap: 'wrap', gap: 10, alignItems: 'center' }}>
              {htmlMsg.trackers.length
                ? <Chip tone="warn" text={trackerText(htmlMsg.trackers)} />
                : null}
              <View style={{ flex: 1 }} />
              <Pressable onPress={() => setOriginal(null)} accessibilityRole="button" hitSlop={10}>
                <T v="meta" weight="semi" c="accText">Show text</T>
              </Pressable>
            </View>
          </View>
          <Hairline />
          <HtmlFrame key={`${htmlMsg.id}:${images}`} url={api.htmlUrl(htmlMsg.id, images)} headers={headers} />
        </View>
      ) : (
        <ScrollView contentContainerStyle={{ paddingBottom: 24 }}>
          {title}
          <Hairline />
          <Letters key={id} messages={doc.messages} onOriginal={frameOk ? (mid) => setOriginal(mid) : undefined} />
        </ScrollView>
      )}

      {failed ? (
        <View style={{ paddingHorizontal: gutter, paddingBottom: 8 }}><T v="meta" c="warn" accessibilityRole="alert">That did not go through. The mail stays here.</T></View>
      ) : null}
      <View style={{ borderTopWidth: StyleSheet.hairlineWidth, borderTopColor: c.line, backgroundColor: c.bg,
        paddingHorizontal: gutter - 6, paddingTop: 10, paddingBottom: insets.bottom + 10, flexDirection: 'row', gap: 8 }}>
        <Button label="Done" left={<Icon name="check" color={c.fg} size={14} />} onPress={() => overflow(() => done(t, (viewParam as MailView | undefined) ?? t.container), true)}
          style={{ flex: 1, paddingHorizontal: 10 }} accessibilityLabel={(viewParam ?? t.container) === 'done' ? 'Back to Needs answer' : 'Done'} />
        <Button label="Later" left={<Icon name="clock" color={c.fg} size={14} />} onPress={() => { setMore(false); void later({ ...t, t: 'thread' }); }}
          style={{ flex: 1, paddingHorizontal: 10 }} />
        <Button kind="accent" label="Reply" onPress={() => reply('reply')} style={{ flex: 1.3, paddingHorizontal: 10 }} />
      </View>

      <Sheet visible={more && moving} onClose={() => { setMore(false); setMoving(false); }} title="Move to">
        {MOVE_TO.filter((v) => v !== t.container).map((v) => (
          <SheetItem key={v} label={VIEW_TITLE[v]}
            onPress={() => overflow(() => act([{ op: 'move', ids: [id], to: v }], `Moved to ${VIEW_TITLE[v]}`), true)} />
        ))}
      </Sheet>
      <Sheet visible={more && !moving} onClose={() => setMore(false)}>
        <SheetItem label="Reply all" onPress={() => { setMore(false); reply('reply_all'); }} />
        <SheetItem label="Move…" onPress={() => setMoving(true)} />
        <SheetItem label={t.state.todo ? 'Not a to-do' : 'To do'}
          onPress={() => overflow(() => act([{ op: 'todo', ids: [id], on: !t.state.todo, prev: t.container }], 'To do'), !t.state.todo)} />
        <SheetItem label={t.state.aside ? 'Put back' : 'Set aside'}
          onPress={() => overflow(() => act([{ op: 'aside', ids: [id], on: !t.state.aside }], 'Set aside'), false)} />
        <SheetItem label="Mark unread" onPress={() => overflow(() => act([{ op: 'unread', ids: [id] }], 'Unread'), true)} />
        <View style={{ paddingVertical: 6 }}><Hairline inset={gutter} right={gutter} /></View>
        <SheetItem label="Delete" danger onPress={() => overflow(() => act([{ op: 'trash', ids: [id] }], 'Deleted'), true)} />
      </Sheet>
    </View>
  );
}

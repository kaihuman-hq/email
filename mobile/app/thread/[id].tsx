// Thread: serif subject, sender line, marks; older messages fold to one line, the newest is open.
// Plain text is native; HTML mail shows its text first with "Show original" (newsletters open the
// original at once). Fixed footer: Done · Later · Reply, overflow in a sheet. Marks read after 1 s.
import { useEffect, useMemo, useState } from 'react';
import { Platform, Pressable, ScrollView, StyleSheet, View } from 'react-native';
import Animated from 'react-native-reanimated';
import { useSafeAreaInsets } from 'react-native-safe-area-context';
import { router, useLocalSearchParams } from 'expo-router';
import type { Msg, ThreadDoc, View as MailView } from '../../src/api/types';
import { useApi, useMode } from '../../src/api/client';
import { useMarkRead, useThread } from '../../src/data/queries';
import { foldDate } from '../../src/time-core';
import { enter, gutter, useTheme } from '../../src/theme';
import { Bar, IconButton } from '../../src/ui/Bar';
import { BodyText } from '../../src/ui/BodyText';
import { Button } from '../../src/ui/Button';
import { Empty } from '../../src/ui/Empty';
import { Hairline } from '../../src/ui/Hairline';
import { HtmlFrame } from '../../src/ui/HtmlFrame';
import { Icon } from '../../src/ui/Icon';
import { Sheet, SheetItem } from '../../src/ui/Sheet';
import { T } from '../../src/ui/T';
import { Tile } from '../../src/ui/Tile';
import { act, done, later } from '../../src/ui/acts';
import { nowS, tzo } from '../../src/ui/clock';
import { allOk, canLater } from '../../src/ui/acts-core';
import { nextAfter } from '../../src/ui/queue';
import { VIEW_TITLE } from '../../src/ui/views';

const MOVE_TO = ['needs-answer', 'waiting', 'feed', 'paper-trail', 'done'] as const;

const who = (m: Msg) => (m.from.mine ? 'You' : m.from.name || m.from.addr);

function size(n?: number) {
  if (!n) return '';
  if (n < 1024) return `${n} B`;
  if (n < 1024 * 1024) return `${Math.round(n / 1024)} KB`;
  return `${(n / 1024 / 1024).toFixed(1)} MB`;
}

function Chip({ text, icon, tone = 'mut' }: { text: string; icon?: 'clip'; tone?: 'mut' | 'accText' | 'warn' }) {
  const { c } = useTheme();
  return (
    <View style={{ flexDirection: 'row', alignItems: 'center', gap: 6, borderRadius: 999, borderWidth: 1, borderColor: c.line,
      paddingHorizontal: 12, paddingVertical: 6, maxWidth: '100%' }}>
      {icon ? <Icon name={icon} color={c.mut} size={12} /> : null}
      <T v="small" weight="medium" c={tone} numberOfLines={1} style={{ flexShrink: 1 }}>{text}</T>
    </View>
  );
}

function Notice({ text, action, onPress }: { text: string; action: string; onPress: () => void }) {
  const { c } = useTheme();
  return (
    <Pressable onPress={onPress} accessibilityRole="button" accessibilityLabel={`${text}. ${action}`}
      style={({ pressed }) => ({ flexDirection: 'row', alignItems: 'center', gap: 10, paddingVertical: 10, paddingHorizontal: 14,
        borderRadius: 14, backgroundColor: c.pane, borderWidth: StyleSheet.hairlineWidth * 2, borderColor: c.line, opacity: pressed ? 0.7 : 1 })}>
      <T v="meta" c="mut" style={{ flex: 1 }}>{text}</T>
      <T v="meta" weight="semi" c="accText">{action}</T>
    </Pressable>
  );
}

function Folded({ m, onPress }: { m: Msg; onPress: () => void }) {
  const { c } = useTheme();
  const line = m.text.replace(/\s+/g, ' ').trim();
  return (
    <Pressable onPress={onPress} accessibilityRole="button" accessibilityLabel={`${who(m)}, ${foldDate(m.at, nowS(), tzo())}. Show message`}
      style={({ pressed }) => ({ flexDirection: 'row', alignItems: 'center', gap: 12, paddingHorizontal: gutter, paddingVertical: 14,
        backgroundColor: pressed ? c.line : 'transparent' })}>
      <Tile tile={m.from.tile} size={26} />
      <T v="row2" numberOfLines={1} style={{ flex: 1 }} c="mut">
        <T v="row2" weight="medium" c="fg2">{who(m)}</T>
        {`  ${foldDate(m.at, nowS(), tzo())}  ·  ${line}`}
      </T>
    </Pressable>
  );
}

function Header({ m }: { m: Msg }) {
  const to = m.to.length ? `to ${m.to.slice(0, 2).join(', ')}${m.to.length > 2 ? ` +${m.to.length - 2}` : ''}` : '';
  return (
    <View style={{ flexDirection: 'row', alignItems: 'center', gap: 12 }}>
      <Tile tile={m.from.tile} size={36} />
      <View style={{ flex: 1 }}>
        <View style={{ flexDirection: 'row', alignItems: 'baseline', gap: 8 }}>
          <T v="row1" weight="semi" numberOfLines={1} style={{ flexShrink: 1 }}>{who(m)}</T>
          <View style={{ flex: 1 }} />
          <T v="meta" c="mut">{foldDate(m.at, nowS(), tzo())}</T>
        </View>
        <T v="meta" c="mut" numberOfLines={1}>{m.from.mine ? to : `${m.from.addr}${to ? `  ·  ${to}` : ''}`}</T>
      </View>
    </View>
  );
}

function OpenMessage({ m, onOriginal }: { m: Msg; onOriginal?: () => void }) {
  return (
    <View style={{ paddingHorizontal: gutter, paddingTop: 18, paddingBottom: 22, gap: 16 }}>
      <Header m={m} />
      {m.trackers.length ? (
        <View style={{ flexDirection: 'row' }}>
          <Chip tone="warn" text={`Tracker stopped · ${m.trackers[0]}${m.trackers.length > 1 ? ` +${m.trackers.length - 1}` : ''}`} />
        </View>
      ) : null}
      {m.has_html && onOriginal ? <Notice text="This mail has a designed version." action="Show original" onPress={onOriginal} /> : null}
      <BodyText text={m.text} />
      {m.attachments.length ? (
        <View style={{ flexDirection: 'row', flexWrap: 'wrap', gap: 8 }}>
          {m.attachments.map((a) => <Chip key={a.n} icon="clip" text={`${a.name}${a.size ? `  ${size(a.size)}` : ''}`} tone="accText" />)}
        </View>
      ) : null}
    </View>
  );
}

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
  const [opened, setOpened] = useState<Set<string>>(new Set());
  const [original, setOriginal] = useState<string | null>(null);
  const [images, setImages] = useState(false);
  const [more, setMore] = useState(false);
  const [moving, setMoving] = useState(false);
  useEffect(() => {
    setOpened(new Set()); setImages(false);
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
                ? <Chip tone="warn" text={`Tracker stopped · ${htmlMsg.trackers[0]}${htmlMsg.trackers.length > 1 ? ` +${htmlMsg.trackers.length - 1}` : ''}`} />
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
          {doc.messages.map((m) => {
            const open = m.id === last?.id || opened.has(m.id);
            return (
              <View key={m.id}>
                {open
                  ? <OpenMessage m={m} onOriginal={frameOk ? () => setOriginal(m.id) : undefined} />
                  : <Folded m={m} onPress={() => setOpened((s) => new Set(s).add(m.id))} />}
                {m.id !== last?.id ? <Hairline inset={gutter} right={gutter} /> : null}
              </View>
            );
          })}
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

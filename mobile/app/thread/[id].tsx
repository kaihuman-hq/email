// Thread: serif subject, sender line, marks; then the messages as letters (src/clear/Letters.tsx):
// newest and unread ones open, older read ones quiet lines on a rail, a long run a "N earlier" stack.
// Plain text is native; HTML mail shows its text first with "Show original" (newsletters open the
// original at once). Fixed footer: Done · Later · Forward · Reply; `⋯` opens the Thread actions sheet
// (src/sheets/ThreadActions.tsx) and its sub-sheets, one open at a time. Marks read after 1 s.
import { useEffect, useMemo, useState } from 'react';
import { Linking, Platform, Pressable, ScrollView, StyleSheet, View } from 'react-native';
import Animated from 'react-native-reanimated';
import { useSafeAreaInsets } from 'react-native-safe-area-context';
import { router, useLocalSearchParams } from 'expo-router';
import { goBack } from '../../src/nav/back';
import type { Container, ThreadDoc, View as MailView, View2, Who } from '../../src/api/types';
import { useApi, useMode } from '../../src/api/client';
import { useMarkRead, useThread } from '../../src/data/queries';
import { Chip, Letters, Notice, trackerText } from '../../src/clear/Letters';
import { foldDate } from '../../src/time-core';
import { enter, gutter, useTheme, brand } from '../../src/theme';
import { Bar, IconButton } from '../../src/ui/Bar';
import { StatusScrim } from '../../src/ui/TopActions';
import { Button } from '../../src/ui/Button';
import { Empty } from '../../src/ui/Empty';
import { Hairline } from '../../src/ui/Hairline';
import { HtmlFrame } from '../../src/ui/HtmlFrame';
import { Icon } from '../../src/ui/Icon';
import { T } from '../../src/ui/T';
import { act, done, later } from '../../src/ui/acts';
import { nowS, tzo } from '../../src/ui/clock';
import { allOk } from '../../src/ui/acts-core';
import { nextAfter } from '../../src/ui/queue';
import { VIEW_TITLE } from '../../src/ui/views';
import { useConfig, useThreadRefresh } from '../../src/data/queries-triage';
import { queryClient } from '../../src/data/cache';
import { haptics } from '../../src/actions/haptics';
import { showPill } from '../../src/actions/pill';
import { ERROR_MS, INFO_MS } from '../../src/actions/pill-core';
import { ThreadActions } from '../../src/sheets/ThreadActions';
import { leaves, todoLink, type ActKey } from '../../src/sheets/actions-core';
import { pickOps } from '../../src/sheets/picker-core';
import { LabelPicker } from '../../src/sheets/LabelPicker';
import { ProjectPicker } from '../../src/sheets/ProjectPicker';
import { Move } from '../../src/sheets/Move';
import { Remind } from '../../src/sheets/Remind';
import { DeleteIn } from '../../src/sheets/DeleteIn';
import { RuleFromMail } from '../../src/sheets/RuleFromMail';
import { Sender } from '../../src/sheets/Sender';
import { Invite } from '../../src/thread/Invite';
import { deleteDate, formatDay, formatFuture } from '../../src/when-core';

type SheetKind = 'actions' | 'label' | 'project' | 'remind' | 'delete' | 'rule' | 'sender' | 'move' | null;

function Marks({ doc }: { doc: ThreadDoc }) {
  const t = doc.thread;
  const marks = [VIEW_TITLE[t.container]];
  if (t.state.todo) marks.push('To do');
  if (t.state.aside) marks.push('Set aside');
  if (t.state.muted) marks.push('Muted');
  if (t.state.remind_at) marks.push(`Reminder ${formatFuture(new Date(t.state.remind_at * 1000), new Date())}`);
  if (t.state.delete_on) marks.push(`Deletes ${formatDay(t.state.delete_on, new Date())}`);
  marks.push(...(t.projects ?? []), ...t.labels);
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
  useThreadRefresh(id);
  const cfg = useConfig().data;
  // Stable lists: the pickers reset their checks when `lists` changes identity.
  const labelLists = useMemo(() => [doc?.thread.labels ?? []], [doc?.thread.labels]);
  const projectLists = useMemo(() => [doc?.thread.projects ?? []], [doc?.thread.projects]);

  const last = doc?.messages[doc.messages.length - 1];
  // The demo back end has no HTML documents (htmlUrl = about:blank): stay on the text there.
  // A real server needs a Bearer header, which an iframe cannot send: text only on web there.
  const frameOk = !api.htmlUrl('0', false).startsWith('about:')
    && !(Platform.OS === 'web' && mode?.kind === 'server' && mode.token !== 'mock');
  const [failed, setFailed] = useState(false);
  const [original, setOriginal] = useState<string | null>(null);
  const [images, setImages] = useState(false);
  const [sheet, setSheet] = useState<SheetKind>(null);
  const [sender, setSender] = useState<Who | null>(null);
  useEffect(() => {
    setImages(false);
    setOriginal(frameOk && last && last.has_html && last.show_html ? last.id : null);
  }, [id, last?.id]); // eslint-disable-line react-hooks/exhaustive-deps

  const htmlMsg = useMemo(() => doc?.messages.find((m) => m.id === original), [doc, original]);
  const headers = mode?.kind === 'server' ? { Authorization: `Bearer ${mode.token}` } : undefined;

  const back = () => goBack('/list');
  const advance = () => {
    const next = nextAfter(id);
    if (next) router.replace(`/thread/${next}`);
    else back();
  };
  const reply = (m: 'reply' | 'reply_all' | 'forward') => router.push(`/compose?thread=${id}&mode=${m}`);
  const overflow = async (fn: () => Promise<unknown> | void, leave: boolean) => {
    setSheet(null); setFailed(false);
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
  const view = (viewParam as View2 | undefined) ?? t.container;
  const ids = [id];

  const unsubscribe = async () => {
    setSheet(null);
    try {
      const out = await api.unsubscribe(id);
      if (out.method === 'link' && out.url) void Linking.openURL(out.url);
      haptics.success();
      showPill({ kind: 'info', text: out.method === 'link' ? 'Unsubscribe page opened · moved to Done' : 'Unsubscribed · moved to Done', ms: INFO_MS });
      for (const k of [['thread', id], ['list'], ['home']]) queryClient.invalidateQueries({ queryKey: k });
      advance();
    } catch {
      haptics.warning();
      showPill({ kind: 'error', text: 'Could not unsubscribe', ms: ERROR_MS });
    }
  };

  const pick = (key: ActKey) => {
    const leave = leaves(key, t);
    switch (key) {
      case 'done': return overflow(() => done(t, view as MailView), true);
      case 'later': setSheet(null); return void later({ ...t, t: 'thread' });
      case 'move': return setSheet('move');
      case 'todo': return overflow(() => act([{ op: 'todo', ids, on: !t.state.todo, prev: t.container }], t.state.todo ? 'Not a to-do' : 'To do'), leave);
      case 'reply_all': setSheet(null); return reply('reply_all');
      case 'forward': setSheet(null); return reply('forward');
      case 'label': return setSheet('label');
      case 'project': return setSheet('project');
      case 'remind': return setSheet('remind');
      case 'delete_after': return setSheet('delete');
      case 'rule': return setSheet('rule');
      case 'mute': return overflow(() => act([{ op: 'mute', ids, on: !t.state.muted }], t.state.muted ? 'Unmuted' : 'Muted'), leave);
      case 'needs': return overflow(() => act([{ op: 'needs', ids, on: !t.needs }], t.needs ? 'Not needed from you' : 'Needs you'), leave);
      case 'unsub': return void unsubscribe();
      case 'kaihuman': setSheet(null); return void Linking.openURL(todoLink(cfg?.kaihuman_url ?? '', t.subject, ''));
      case 'aside': return overflow(() => act([{ op: 'aside', ids, on: !t.state.aside }], t.state.aside ? 'Put back' : 'Set aside'), leave);
      case 'unread': return overflow(() => act([{ op: 'unread', ids }], 'Unread'), leave);
      case 'spam': return overflow(() => act([{ op: 'spam', ids }], 'Spam'), leave);
      case 'not_spam': return overflow(() => act([{ op: 'not_spam', ids }], 'Not spam'), leave);
      case 'trash': return overflow(() => act([{ op: 'trash', ids }], 'Deleted'), leave);
    }
  };
  const picked = (op: 'label' | 'project', d: { add: string[]; remove: string[] }) => {
    const ops = pickOps(op, ids, d);
    if (!ops.length) { setSheet(null); return; }
    return overflow(() => act(ops, op === 'label' ? 'Labels changed' : 'Project changed'), false);
  };
  const moveTo = (to: Container) => overflow(() => act([{ op: 'move', ids, to }], `Moved to ${VIEW_TITLE[to]}`), true);

  const title = (
    <Animated.View entering={enter(reduceMotion)} style={{ paddingHorizontal: gutter, paddingTop: 8, paddingBottom: 18, gap: 10 }}>
      <Marks doc={doc} />
      <T v="title" selectable accessibilityRole="header" numberOfLines={htmlMsg ? 2 : undefined}>{t.subject || '(no subject)'}</T>
      <T v="meta" c="mut">
        {`${t.from.mine ? 'You' : t.from.name || t.from.addr}${doc.messages.length > 1 ? `  ·  ${doc.messages.length} messages` : htmlMsg ? `  ·  ${foldDate(htmlMsg.at, nowS(), tzo())}` : ''}`}
      </T>
    </Animated.View>
  );

  // Top action space: back, Delete, More actions. In the text reader it scrolls away with the letters;
  // over an HTML frame (which scrolls on its own) it stays.
  const top = <Bar onBack={back} right={<>{view === 'trash' ? null : <IconButton icon="trash" label="Delete" onPress={() => pick('trash')} />}<IconButton icon="more" label="More actions" onPress={() => setSheet('actions')} /></>} />;

  return (
    <View style={{ flex: 1, backgroundColor: c.bg }}>
      {htmlMsg ? (
        <View style={{ flex: 1 }}>
          {top}
          {title}
          {doc.invite ? <View style={{ paddingBottom: 14, marginTop: -16 }}><Invite id={id} inv={doc.invite} /></View> : null}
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
          {top}
          {title}
          <Hairline />
          {doc.invite ? <Invite id={id} inv={doc.invite} /> : null}
          <Letters key={id} messages={doc.messages} onOriginal={frameOk ? (mid) => setOriginal(mid) : undefined}
            onSender={(m) => { setSender(m.from); setSheet('sender'); }} />
        </ScrollView>
      )}
      {htmlMsg ? null : <StatusScrim />}

      {failed ? (
        <View style={{ paddingHorizontal: gutter, paddingBottom: 8 }}><T v="meta" c="warn" accessibilityRole="alert">That did not go through. The mail stays here.</T></View>
      ) : null}
      <View style={{ borderTopWidth: StyleSheet.hairlineWidth, borderTopColor: c.line, backgroundColor: c.bg,
        paddingHorizontal: gutter - 6, paddingTop: 10, paddingBottom: insets.bottom + 10, flexDirection: 'row', gap: 8 }}>
        <Button label="Done" left={<Icon name="check" color={c.fg} size={14} />} onPress={() => pick('done')}
          style={{ flex: 1, paddingHorizontal: 8 }} accessibilityLabel={view === 'done' ? 'Back to Needs answer' : 'Done'} />
        <Button label="Later" left={<Icon name="clock" color={c.fg} size={14} />} onPress={() => pick('later')}
          style={{ flex: 1, paddingHorizontal: 8 }} />
        <Button label="Forward" accessibilityLabel="Forward" onPress={() => reply('forward')} style={{ flex: 1, paddingHorizontal: 8 }} />
        <Button kind="accent" label="Reply" left={<Icon name="reply" color={brand.ink} size={14} />} onPress={() => reply('reply')} style={{ flex: 1.2, paddingHorizontal: 8 }} />
      </View>

      <ThreadActions open={sheet === 'actions'} onClose={() => setSheet(null)} doc={doc} cfg={cfg ?? {}} view={view} onPick={pick} />
      <Move open={sheet === 'move'} onClose={() => setSheet(null)} current={t.container} onMove={moveTo}
        onDelete={() => overflow(() => act([{ op: 'trash', ids }], 'Deleted'), true)} />
      <LabelPicker open={sheet === 'label'} onClose={() => setSheet(null)} lists={labelLists} onDone={(d) => picked('label', d)} />
      <ProjectPicker open={sheet === 'project'} onClose={() => setSheet(null)} lists={projectLists} onDone={(d) => picked('project', d)} />
      <Remind open={sheet === 'remind'} onClose={() => setSheet(null)} current={t.state.remind_at}
        onPick={(at) => overflow(() => act([{ op: 'remind', ids, at }], at ? `Reminder ${formatFuture(new Date(at * 1000), new Date())}` : 'Reminder cleared'), false)} />
      <DeleteIn open={sheet === 'delete'} onClose={() => setSheet(null)} days={cfg?.delete_after_days} current={t.state.delete_on}
        onPick={(n) => overflow(() => act([{ op: 'delete_after', ids, days: n }], n ? `Deletes ${formatDay(deleteDate(new Date(), n), new Date())}` : 'Deletion cancelled'), false)} />
      <RuleFromMail open={sheet === 'rule'} onClose={() => setSheet(null)} threadId={id} />
      <Sender open={sheet === 'sender'} onClose={() => setSheet(null)} who={sender} />
    </View>
  );
}

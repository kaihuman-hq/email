// Compose (reply or new). Drafts autosave to /drafts/{key}; Cancel keeps them.
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import type React from 'react';
import * as DocumentPicker from 'expo-document-picker';
import { KeyboardAvoidingView, Platform, Pressable, ScrollView, StyleSheet, Text, TextInput, View } from 'react-native';
import { useLocalSearchParams } from 'expo-router';
import { goBack } from '../src/nav/back';
import { useSafeAreaInsets } from 'react-native-safe-area-context';
import { useApi } from '../src/api/client';
import type { Identity, SendIn, Upload } from '../src/api/types';
import { usePalette } from '../src/actions/palette';
import { showPill } from '../src/actions/pill';
import { sentPill } from '../src/actions/run';
import { haptics } from '../src/actions/haptics';
import { brand, font, space } from '../src/theme/tokens';
import { Recipients } from '../src/compose/Recipients';
import { Photo } from '../src/compose/Photo';
import { SendMenu, type SendChoice } from '../src/sheets/SendMenu';
import { ProjectPicker } from '../src/sheets/ProjectPicker';
import { rememberSent, sentForm } from '../src/compose/last-sent';
import { chipsOf, draftKey, forwardSubject, fromServer, isEmpty, replySubject, schedule, toServer, validAddr, type Form } from '../src/compose/draft-core.ts';
import { uploads as uploadTracker, waitText } from '../src/compose/upload-core.ts';

const blank = (mode: Form['mode']): Form => ({ to: [], cc: [], bcc: [], subject: '', body: '', mode, from: '', uploads: [] });
const DAY = ['Sun', 'Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat'];

export default function ComposeScreen() {
  // `resend`: "Edit and resend" of a failed outbox row; `draft`: a stored new-mail draft (`new:<id>`).
  const q = useLocalSearchParams<{ thread?: string; mode?: string; restore?: string; resend?: string; draft?: string }>();
  const mode: Form['mode'] = q.mode === 'forward' && q.thread ? 'forward' : q.mode === 'reply_all' ? 'reply_all' : q.mode === 'reply' || q.thread ? 'reply' : 'new';
  const key = q.resend ? `resend:${q.resend}` : !q.thread && q.draft?.startsWith('new') ? q.draft : draftKey(q.thread, mode === 'forward');
  const isReply = mode !== 'new';
  const bodyRef = useRef<React.ComponentRef<typeof TextInput>>(null);
  const p = usePalette();
  const api = useApi();
  const ins = useSafeAreaInsets();

  const [form, setForm] = useState<Form>(blank(mode));
  const [ids, setIds] = useState<Identity[]>([]);
  const [showCc, setShowCc] = useState(false);
  const [quote, setQuote] = useState<'below' | 'none'>('below');
  const [quoted, setQuoted] = useState('');
  const [busy, setBusy] = useState(false);
  const [ready, setReady] = useState(false);
  const [menu, setMenu] = useState(false);
  const [projPick, setProjPick] = useState(false);
  const [adding, setAdding] = useState(false);
  /** Files of the failed row a resend carries (the server attaches them via `resend_of`). */
  const [resentFiles, setResentFiles] = useState<Upload[]>([]);
  const resendThread = useRef<string | undefined>(undefined);
  /** Uploads in flight (Files and Photo): Send waits for them. */
  const up = useRef(uploadTracker());
  const [waiting, setWaiting] = useState<string | null>(null);
  const project = form.project ?? '';

  const opened = useRef<Form>(blank(mode));
  const formRef = useRef(form);
  const rev = useRef<number | undefined>(undefined);
  const sched = useRef(schedule());
  const sentOk = useRef(false);
  /** Names of uploads known on this device (done in this session or listed by the draft). */
  const known = useRef(new Map<string, Upload>());
  const saving = useRef<Promise<void> | null>(null);
  const again = useRef(false);
  /** Send in flight: Send and a SendMenu row in the same frame must not send twice. */
  const sending = useRef(false);
  const projectLists = useMemo(() => (project ? [[project]] : [[]]), [project]);
  formRef.current = form;

  // formRef is updated at once (not in a state updater): a Send waiting for uploads reads it
  // right after the last upload landed.
  const edit = useCallback((patch: Partial<Form>) => {
    const n = { ...formRef.current, ...patch };
    formRef.current = n;
    setForm(n);
    sched.current.edit(Date.now());
  }, []);
  const uploadPhase = useCallback((phase: 'start' | boolean) => {
    if (phase === 'start') up.current.start(1); else up.current.one(phase);
    setWaiting((w) => (w === null ? null : waitText(up.current.state())));
  }, []);

  // Open: identities, reply prefill, then the stored draft (or the undone send) over it.
  useEffect(() => {
    let live = true;
    (async () => {
      let base = blank(mode);
      try {
        const [{ identities }, doc] = await Promise.all([api.identities(), q.thread ? api.thread(q.thread) : Promise.resolve(null)]);
        if (!live) return;
        setIds(identities);
        base.from = (identities.find((i) => i.default) ?? identities[0])?.addr ?? '';
        if (doc) {
          base = mode === 'forward'
            ? { ...base, subject: forwardSubject(doc.thread.subject) }
            : { ...base, from: doc.reply.from || base.from, to: doc.reply.to, cc: mode === 'reply_all' ? doc.reply.cc : [], subject: doc.reply.subject ? replySubject(doc.reply.subject) : replySubject(doc.thread.subject) };
          const m = doc.messages[doc.messages.length - 1];
          if (m) setQuoted(`Quoted: ${m.from.name || m.from.addr}, ${DAY[new Date(m.at * 1000).getDay()]}`);
        }
        if (q.resend) {
          const r = await api.outbox.resend(q.resend);
          if (!live) return;
          resendThread.current = r.thread;
          setResentFiles(((r.uploads ?? []) as (Upload | string)[]).map((u) => (typeof u === 'string' ? { id: u, name: 'Attachment', size: 0, type: '' } : u)));
          setQuote(r.quote === 'none' ? 'none' : 'below');
          base = {
            ...base, from: r.from || base.from, to: r.to ?? [], cc: r.cc ?? [], bcc: r.bcc ?? [], subject: r.subject ?? '',
            body: r.body ?? '', mode: r.mode ?? 'new', ...(r.project ? { project: r.project } : {}),
          };
        }
      } catch { /* offline: an empty form still works for drafting */ }
      opened.current = base;
      let f = base;
      const back = q.restore ? sentForm(q.restore) : undefined;
      if (back) { f = back.form; setQuote(back.quote); }
      else {
        try {
          const d = await api.draft.get(key);
          if (d) {
            const listed = (d as { atts?: unknown }).atts;
            if (Array.isArray(listed)) for (const a of listed as Upload[]) if (a?.id && a.name) known.current.set(a.id, a);
            const r = (d as { rev?: unknown }).rev;
            if (typeof r === 'number') rev.current = r;
            const cand = fromServer(d as { body?: unknown; fields?: unknown }, base);
            if (!isEmpty(cand, base)) f = cand;
          }
        } catch { /* no draft */ }
      }
      if (!live) return;
      formRef.current = f;
      setForm(f);
      setShowCc(f.cc.length > 0);
      setReady(true);
    })();
    return () => { live = false; };
  }, [api, key, mode, q.thread, q.restore, q.resend]);

  // One PUT of the current form. A refused PUT (409: another writer moved the rev, e.g. the draft
  // last-sent.ts wrote back after an undone send) is "keep mine": this device is the active editor,
  // so read the server rev and PUT once more on top of it; a second failure keeps the form local.
  // Merge note: Api.draft.put should return {rev} (the server answers {"rev": n}); then take that
  // instead of counting `rev + 1` here.
  const putOnce = useCallback(async () => {
    const body = () => toServer(formRef.current, Date.now(), rev.current ?? 0);
    try {
      await api.draft.put(key, body());
      rev.current = (rev.current ?? 0) + 1; // every accepted PUT bumps the server rev by one
      return;
    } catch { /* 409 or offline: try "keep mine" once */ }
    try {
      const d = await api.draft.get(key);
      const r = (d as { rev?: unknown } | null)?.rev;
      rev.current = typeof r === 'number' ? r : 0;
      await api.draft.put(key, body());
      rev.current += 1;
    } catch { /* offline or refused again: keep local, stop */ }
  }, [api, key]);

  // Saves never overlap: a save asked for while one is in flight runs once after it.
  const save = useCallback((): Promise<void> => {
    sched.current.saved();
    if (saving.current) { again.current = true; return saving.current; }
    const run = (async () => {
      do { again.current = false; await putOnce(); } while (again.current);
    })().finally(() => { saving.current = null; });
    saving.current = run;
    return run;
  }, [putOnce]);

  useEffect(() => {
    const t = setInterval(() => { if (sched.current.due(Date.now())) void save(); }, 500);
    return () => {
      clearInterval(t);
      if (sentOk.current || !sched.current.dirty()) return;
      if (isEmpty(formRef.current, opened.current)) api.draft.del(key).catch(() => {});
      else void save();
    };
  }, [api, key, save]);

  // Focus the body of a reply once the prefill landed (autoFocus only works on mount).
  useEffect(() => { if (ready && isReply && mode !== 'forward') { const t = setTimeout(() => bodyRef.current?.focus(), 60); return () => clearTimeout(t); } }, [ready, isReply, mode]);
  const valid = form.to.length > 0 && form.to.every(validAddr) && form.cc.every(validAddr) && (form.body.trim() !== '' || form.uploads.length > 0 || resentFiles.length > 0 || ((!isReply || mode === 'forward') && form.subject.trim() !== ''));

  const cancel = () => {
    if (sched.current.dirty() && !isEmpty(formRef.current, opened.current)) showPill({ kind: 'info', text: 'Draft saved' });
    goBack();
  };

  const addFiles = async () => {
    if (adding) return;
    setAdding(true);
    try {
      const r = await DocumentPicker.getDocumentAsync({ multiple: true, copyToCacheDirectory: true });
      if (r.canceled) return;
      r.assets.forEach(() => uploadPhase('start'));
      for (const a of r.assets) {
        try {
          const blob = await (await fetch(a.uri)).blob();
          const u = await api.upload(a.name, a.mimeType ?? (blob.type || 'application/octet-stream'), blob);
          known.current.set(u.id, u);
          edit({ uploads: [...formRef.current.uploads, u.id] }); // each file joins the form as it lands
          uploadPhase(true);
        } catch (e) {
          uploadPhase(false);
          showPill({ kind: 'error', text: `${a.name} not added · ${e instanceof Error ? e.message : 'failed'}` });
        }
      }
    } catch (e) {
      showPill({ kind: 'error', text: `Files not added · ${e instanceof Error ? e.message : 'failed'}` });
    } finally { setAdding(false); }
  };

  const send = async (c?: SendChoice) => {
    if (!valid || busy || sending.current) return;
    sending.current = true;
    setMenu(false);
    setBusy(true);
    if (up.current.busy()) {
      // Send during uploads: wait, then go by itself; a failed upload stops it.
      setWaiting(waitText(up.current.state()));
      const r = await up.current.settled();
      setWaiting(null);
      if (!r.ok) {
        haptics.warning();
        showPill({ kind: 'error', text: 'Not sent · a file did not upload', ms: 6000 });
        sending.current = false;
        setBusy(false);
        return;
      }
    }
    const f: Form = formRef.current; // form.uploads is the one truth for attachments
    const input: SendIn = {
      from: f.from, to: f.to, cc: f.cc, bcc: f.bcc, subject: f.subject, body: f.body, thread: q.thread ?? resendThread.current, mode: f.mode,
      quote, uploads: f.uploads, draft_key: key, tzo: new Date().getTimezoneOffset(),
      ...(f.project ? { project: f.project } : {}),
      ...(q.resend ? { resend_of: q.resend } : {}),
      ...(c && 'send_at' in c ? { send_at: c.send_at } : {}),
      ...(c && 'after' in c ? { after: c.after } : {}),
    };
    try {
      const out = await api.send(input);
      sentOk.current = true;
      rememberSent(out.outbox_id, { form: f, thread: q.thread, quote });
      api.draft.del(key).catch(() => {});
      sentPill(out, c && 'send_at' in c ? c.text : c && 'after' in c ? `Sent · moved to ${c.after === 'done' ? 'Done' : 'Waiting'}` : 'Sent');
      goBack();
    } catch (e) {
      haptics.warning();
      showPill({ kind: 'error', text: `Not sent · ${e instanceof Error ? e.message : 'try again'}` });
      sending.current = false;
      setBusy(false);
    }
  };

  return (
    <KeyboardAvoidingView style={[st.fill, { backgroundColor: p.bg, paddingTop: Platform.OS === 'web' ? ins.top + space.s : ins.top > 0 ? 0 : space.s }]} behavior={Platform.OS === 'ios' ? 'padding' : undefined}>
      <View style={st.bar}>
        <Pressable accessibilityRole="button" accessibilityLabel="Cancel, keeps the draft" onPress={cancel} style={st.hit}><Text style={[st.link, { color: p.fg2 }]}>Cancel</Text></Pressable>
        <Text style={[st.title, { color: p.fg }]} accessibilityRole="header">{mode === 'forward' ? 'Forward' : mode === 'reply_all' ? 'Reply all' : isReply ? 'Reply' : 'New mail'}</Text>
        <View style={st.sendWrap}>
          <Pressable accessibilityRole="button" accessibilityLabel="Send" accessibilityState={{ disabled: !valid || busy }} disabled={!valid || busy}
            onPress={() => void send()} onLongPress={() => setMenu(true)}
            style={[st.send, { backgroundColor: valid && !busy ? brand.lime : p.line }]}>
            <Text style={[st.sendText, { color: valid && !busy ? brand.ink : p.mut }]}>{waiting ?? (busy ? 'Sending…' : 'Send')}</Text>
          </Pressable>
          <Pressable accessibilityRole="button" accessibilityLabel="Delivery options" disabled={!valid || busy} onPress={() => setMenu(true)}
            style={[st.opts, { backgroundColor: valid && !busy ? brand.lime : p.line }]}>
            <Text style={[st.sendText, { color: valid && !busy ? brand.ink : p.mut }]}>⌄</Text>
          </Pressable>
        </View>
      </View>
      <ScrollView keyboardShouldPersistTaps="handled" contentContainerStyle={{ paddingBottom: ins.bottom + space.xxl }}>
        {!isReply && ids.length > 1 ? (
          <View style={[st.from, { borderBottomColor: p.line }]}>
            <Text style={[st.label, { color: p.mut }]}>From</Text>
            <View style={st.fromList}>
              {ids.map((i) => (
                <Pressable key={i.addr} accessibilityRole="radio" accessibilityState={{ selected: form.from === i.addr }} onPress={() => edit({ from: i.addr })}
                  style={[st.fromChip, { backgroundColor: form.from === i.addr ? p.accSub : 'transparent', borderColor: p.line2 }]}>
                  <Text style={[st.fromText, { color: form.from === i.addr ? p.accText : p.fg2 }]}>{i.name || i.addr} · {i.via}</Text>
                </Pressable>
              ))}
            </View>
          </View>
        ) : null}
        <Recipients label="To" value={form.to} onChange={(to) => edit({ to })} autoFocus={!isReply && ready} />
        {showCc ? <Recipients label="Cc" value={form.cc} onChange={(cc) => edit({ cc })} /> : (
          <Pressable accessibilityRole="button" accessibilityLabel="Add Cc" onPress={() => setShowCc(true)} style={st.ccBtn}>
            <Text style={[st.link, { color: p.accText }]}>Cc</Text>
          </Pressable>
        )}
        {!isReply || mode === 'forward' ? (
          <TextInput value={form.subject} onChangeText={(subject) => edit({ subject })} placeholder="Subject" accessibilityLabel="Subject"
            placeholderTextColor={p.mut} style={[st.subject, { color: p.fg, borderBottomColor: p.line }]} />
        ) : null}
        <TextInput ref={bodyRef} value={form.body} onChangeText={(body) => edit({ body })} placeholder={isReply && mode !== 'forward' ? 'Reply' : 'Message'} accessibilityLabel="Message"
          placeholderTextColor={p.mut} multiline textAlignVertical="top" style={[st.body, { color: p.fg }, Platform.OS === 'web' ? ({ outlineStyle: 'none' } as object) : null]} />
        {isReply && quoted ? (
          <Pressable accessibilityRole="switch" accessibilityState={{ checked: quote === 'below' }} accessibilityLabel={`${quoted}. ${quote === 'below' ? 'Included' : 'Left out'}`}
            onPress={() => setQuote(quote === 'below' ? 'none' : 'below')} style={[st.quote, { borderTopColor: p.line }]}>
            <Text style={[st.quoteText, { color: p.mut, textDecorationLine: quote === 'none' ? 'line-through' : 'none' }]} numberOfLines={1}>{quoted}</Text>
          </Pressable>
        ) : null}
        <Pressable accessibilityRole="button" accessibilityLabel={`Project, ${project || 'None'}`} onPress={() => setProjPick(true)} style={[st.row, { borderTopColor: p.line }]}>
          <Text style={[st.label, { color: p.mut, paddingTop: 0 }]}>Project</Text>
          <Text style={[st.link, { color: project ? p.accText : p.fg2 }]} numberOfLines={1}>{project || 'None'}</Text>
        </Pressable>
        {resentFiles.length ? (
          <View style={st.filesRow} accessible accessibilityLabel={`Files from the failed send: ${resentFiles.map((f) => f.name).join(', ')}`}>
            {resentFiles.map((f) => <Text key={f.id} style={[st.quoteText, { color: p.fg2 }]} numberOfLines={1}>{`Attached · ${f.name}`}</Text>)}
          </View>
        ) : null}
        <Photo files={chipsOf(form.uploads, known.current)} onUpload={uploadPhase} onChange={(f) => {
          for (const u of f) if (!formRef.current.uploads.includes(u.id)) known.current.set(u.id, u); // a new upload
          for (const id of formRef.current.uploads) if (!f.some((u) => u.id === id)) api.uploadDel(id).catch(() => {});
          edit({ uploads: f.map((u) => u.id) });
        }} />
        <View style={st.filesRow}>
          <Pressable accessibilityRole="button" accessibilityLabel="Add files" onPress={addFiles} disabled={adding}
            style={[st.filesBtn, { borderColor: p.line2, opacity: adding ? 0.5 : 1 }]}>
            <Text style={[st.link, { color: p.fg2, fontSize: 14 }]}>{adding ? 'Adding…' : 'Files'}</Text>
          </Pressable>
        </View>
      </ScrollView>
      <SendMenu open={menu} onClose={() => setMenu(false)} replyLike={isReply} onChoose={(c) => void send(c)} />
      <ProjectPicker open={projPick} onClose={() => setProjPick(false)} lists={projectLists} single
        onDone={(d) => { setProjPick(false); const n = d.add[0] ?? ''; edit({ project: n === project ? '' : n }); }} />
    </KeyboardAvoidingView>
  );
}

const st = StyleSheet.create({
  fill: { flex: 1 },
  bar: { flexDirection: 'row', alignItems: 'center', justifyContent: 'space-between', paddingHorizontal: space.l, paddingVertical: space.s, minHeight: 56 },
  hit: { minHeight: 44, justifyContent: 'center' },
  link: { fontFamily: font.sansMedium, fontSize: 16 },
  title: { fontFamily: font.sansSemi, fontSize: 16 },
  sendWrap: { flexDirection: 'row', gap: 2 },
  send: { paddingHorizontal: 18, minHeight: 44, borderTopLeftRadius: 999, borderBottomLeftRadius: 999, justifyContent: 'center' },
  opts: { minWidth: 44, minHeight: 44, borderTopRightRadius: 999, borderBottomRightRadius: 999, alignItems: 'center', justifyContent: 'center' },
  row: { flexDirection: 'row', alignItems: 'center', gap: space.m, marginHorizontal: space.l, minHeight: 44, borderTopWidth: StyleSheet.hairlineWidth },
  filesRow: { paddingHorizontal: space.l, paddingBottom: space.m },
  filesBtn: { paddingHorizontal: 14, minHeight: 44, justifyContent: 'center', alignSelf: 'flex-start', borderRadius: 999, borderWidth: 1 },
  sendText: { fontFamily: font.sansSemi, fontSize: 15 },
  from: { flexDirection: 'row', paddingHorizontal: space.l, paddingVertical: space.s, borderBottomWidth: StyleSheet.hairlineWidth },
  fromList: { flex: 1, flexDirection: 'row', flexWrap: 'wrap', gap: 6 },
  fromChip: { paddingHorizontal: 10, paddingVertical: 6, borderRadius: 999, borderWidth: 1 },
  fromText: { fontFamily: font.sans, fontSize: 13 },
  label: { fontFamily: font.sans, fontSize: 14, width: 58, paddingTop: 8 },
  ccBtn: { paddingHorizontal: space.l, minHeight: 36, justifyContent: 'center' },
  subject: { fontFamily: font.sansMedium, fontSize: 17, paddingHorizontal: space.l, paddingVertical: space.m, borderBottomWidth: StyleSheet.hairlineWidth },
  body: { fontFamily: font.sans, fontSize: 17, lineHeight: 24, paddingHorizontal: space.l, paddingTop: space.m, minHeight: 200 },
  quote: { marginHorizontal: space.l, paddingVertical: space.m, borderTopWidth: StyleSheet.hairlineWidth, minHeight: 44, justifyContent: 'center' },
  quoteText: { fontFamily: font.sans, fontSize: 14 },
});

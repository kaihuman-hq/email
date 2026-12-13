// Compose (reply or new). Drafts autosave to /drafts/{key}; Cancel keeps them.
import { useCallback, useEffect, useRef, useState } from 'react';
import type React from 'react';
import { KeyboardAvoidingView, Platform, Pressable, ScrollView, StyleSheet, Text, TextInput, View } from 'react-native';
import { router, useLocalSearchParams } from 'expo-router';
import { useSafeAreaInsets } from 'react-native-safe-area-context';
import { useApi } from '../src/api/client';
import type { Identity, SendIn, Upload } from '../src/api/types';
import { usePalette } from '../src/actions/palette';
import { showPill } from '../src/actions/pill';
import { sentPill } from '../src/actions/run';
import { haptics } from '../src/actions/haptics';
import { font, space } from '../src/theme/tokens';
import { Recipients } from '../src/compose/Recipients';
import { Photo } from '../src/compose/Photo';
import { rememberSent, sentForm } from '../src/compose/last-sent';
import { draftKey, fromServer, isEmpty, replySubject, schedule, toServer, validAddr, type Form } from '../src/compose/draft-core.ts';

const blank = (mode: Form['mode']): Form => ({ to: [], cc: [], bcc: [], subject: '', body: '', mode, from: '', uploads: [] });
const DAY = ['Sun', 'Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat'];

export default function ComposeScreen() {
  const q = useLocalSearchParams<{ thread?: string; mode?: string; restore?: string }>();
  const mode: Form['mode'] = q.mode === 'reply_all' ? 'reply_all' : q.mode === 'reply' || q.thread ? 'reply' : 'new';
  const key = draftKey(q.thread);
  const isReply = mode !== 'new';
  const bodyRef = useRef<React.ComponentRef<typeof TextInput>>(null);
  const p = usePalette();
  const api = useApi();
  const ins = useSafeAreaInsets();

  const [form, setForm] = useState<Form>(blank(mode));
  const [files, setFiles] = useState<Upload[]>([]);
  const [ids, setIds] = useState<Identity[]>([]);
  const [showCc, setShowCc] = useState(false);
  const [quote, setQuote] = useState<'below' | 'none'>('below');
  const [quoted, setQuoted] = useState('');
  const [busy, setBusy] = useState(false);
  const [ready, setReady] = useState(false);

  const opened = useRef<Form>(blank(mode));
  const formRef = useRef(form);
  const rev = useRef<number | undefined>(undefined);
  const sched = useRef(schedule());
  const sentOk = useRef(false);
  formRef.current = form;

  const edit = useCallback((patch: Partial<Form>) => {
    setForm((f) => { const n = { ...f, ...patch }; formRef.current = n; return n; });
    sched.current.edit(Date.now());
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
          base = { ...base, from: doc.reply.from || base.from, to: doc.reply.to, cc: mode === 'reply_all' ? doc.reply.cc : [], subject: doc.reply.subject ? replySubject(doc.reply.subject) : replySubject(doc.thread.subject) };
          const m = doc.messages[doc.messages.length - 1];
          if (m) setQuoted(`Quoted: ${m.from.name || m.from.addr}, ${DAY[new Date(m.at * 1000).getDay()]}`);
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
  }, [api, key, mode, q.thread, q.restore]);

  const save = useCallback(async () => {
    sched.current.saved();
    try {
      await api.draft.put(key, toServer(formRef.current, Date.now(), rev.current ?? 0));
      rev.current = (rev.current ?? 0) + 1; // every accepted PUT bumps the server rev by one
    } catch { /* 409 or offline: keep local */ }
  }, [api, key]);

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
  useEffect(() => { if (ready && isReply) { const t = setTimeout(() => bodyRef.current?.focus(), 60); return () => clearTimeout(t); } }, [ready, isReply]);
  const valid = form.to.length > 0 && form.to.every(validAddr) && form.cc.every(validAddr) && (form.body.trim() !== '' || form.uploads.length > 0 || (!isReply && form.subject.trim() !== ''));

  const cancel = () => {
    if (sched.current.dirty() && !isEmpty(formRef.current, opened.current)) showPill({ kind: 'info', text: 'Draft saved' });
    router.back();
  };

  const send = async () => {
    if (!valid || busy) return;
    setBusy(true);
    const f: Form = { ...formRef.current, uploads: files.map((u) => u.id) };
    const input: SendIn = {
      from: f.from, to: f.to, cc: f.cc, bcc: f.bcc, subject: f.subject, body: f.body, thread: q.thread, mode: f.mode,
      quote, uploads: f.uploads, draft_key: key, tzo: new Date().getTimezoneOffset(),
    };
    try {
      const out = await api.send(input);
      sentOk.current = true;
      rememberSent(out.outbox_id, { form: f, thread: q.thread, quote });
      api.draft.del(key).catch(() => {});
      sentPill(out);
      router.back();
    } catch (e) {
      haptics.warning();
      showPill({ kind: 'error', text: `Not sent · ${e instanceof Error ? e.message : 'try again'}` });
      setBusy(false);
    }
  };

  return (
    <KeyboardAvoidingView style={[st.fill, { backgroundColor: p.bg, paddingTop: ins.top > 0 ? 0 : space.s }]} behavior={Platform.OS === 'ios' ? 'padding' : undefined}>
      <View style={st.bar}>
        <Pressable accessibilityRole="button" accessibilityLabel="Cancel, keeps the draft" onPress={cancel} style={st.hit}><Text style={[st.link, { color: p.fg2 }]}>Cancel</Text></Pressable>
        <Text style={[st.title, { color: p.fg }]} accessibilityRole="header">{mode === 'reply_all' ? 'Reply all' : isReply ? 'Reply' : 'New mail'}</Text>
        <Pressable accessibilityRole="button" accessibilityLabel="Send" accessibilityState={{ disabled: !valid || busy }} disabled={!valid || busy} onPress={send}
          style={[st.send, { backgroundColor: valid && !busy ? p.acc : p.line }]}>
          <Text style={[st.sendText, { color: valid && !busy ? p.onAcc : p.mut }]}>{busy ? 'Sending…' : 'Send'}</Text>
        </Pressable>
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
        {!isReply ? (
          <TextInput value={form.subject} onChangeText={(subject) => edit({ subject })} placeholder="Subject" accessibilityLabel="Subject"
            placeholderTextColor={p.mut} style={[st.subject, { color: p.fg, borderBottomColor: p.line }]} />
        ) : null}
        <TextInput ref={bodyRef} value={form.body} onChangeText={(body) => edit({ body })} placeholder={isReply ? 'Reply' : 'Message'} accessibilityLabel="Message"
          placeholderTextColor={p.mut} multiline textAlignVertical="top" style={[st.body, { color: p.fg }]} />
        {isReply && quoted ? (
          <Pressable accessibilityRole="switch" accessibilityState={{ checked: quote === 'below' }} accessibilityLabel={`${quoted}. ${quote === 'below' ? 'Included' : 'Left out'}`}
            onPress={() => setQuote(quote === 'below' ? 'none' : 'below')} style={[st.quote, { borderTopColor: p.line }]}>
            <Text style={[st.quoteText, { color: p.mut, textDecorationLine: quote === 'none' ? 'line-through' : 'none' }]} numberOfLines={1}>{quoted}</Text>
          </Pressable>
        ) : null}
        <Photo files={files} onChange={(f) => { setFiles(f); edit({ uploads: f.map((u) => u.id) }); }} />
      </ScrollView>
    </KeyboardAvoidingView>
  );
}

const st = StyleSheet.create({
  fill: { flex: 1 },
  bar: { flexDirection: 'row', alignItems: 'center', justifyContent: 'space-between', paddingHorizontal: space.l, paddingVertical: space.s, minHeight: 56 },
  hit: { minHeight: 44, justifyContent: 'center' },
  link: { fontFamily: font.sansMedium, fontSize: 16 },
  title: { fontFamily: font.sansSemi, fontSize: 16 },
  send: { paddingHorizontal: 18, minHeight: 40, borderRadius: 999, justifyContent: 'center' },
  sendText: { fontFamily: font.sansSemi, fontSize: 15 },
  from: { flexDirection: 'row', paddingHorizontal: space.l, paddingVertical: space.s, borderBottomWidth: StyleSheet.hairlineWidth },
  fromList: { flex: 1, flexDirection: 'row', flexWrap: 'wrap', gap: 6 },
  fromChip: { paddingHorizontal: 10, paddingVertical: 6, borderRadius: 999, borderWidth: 1 },
  fromText: { fontFamily: font.sans, fontSize: 13 },
  label: { fontFamily: font.sans, fontSize: 14, width: 44, paddingTop: 8 },
  ccBtn: { paddingHorizontal: space.l, minHeight: 36, justifyContent: 'center' },
  subject: { fontFamily: font.sansMedium, fontSize: 17, paddingHorizontal: space.l, paddingVertical: space.m, borderBottomWidth: StyleSheet.hairlineWidth },
  body: { fontFamily: font.sans, fontSize: 17, lineHeight: 24, paddingHorizontal: space.l, paddingTop: space.m, minHeight: 200 },
  quote: { marginHorizontal: space.l, paddingVertical: space.m, borderTopWidth: StyleSheet.hairlineWidth, minHeight: 44, justifyContent: 'center' },
  quoteText: { fontFamily: font.sans, fontSize: 14 },
});

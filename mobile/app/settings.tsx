// Settings, a full screen of inset grouped lists: Account, Notifications, Mail, Signatures, Look, Lock.
import { useEffect, useState, type ReactNode } from 'react';
import AsyncStorage from '@react-native-async-storage/async-storage';
import { Platform, Pressable, ScrollView, Switch, View } from 'react-native';
import { router } from 'expo-router';
import { useApi } from '../src/api/client';
import { haptics } from '../src/actions/haptics';
import { invalidate, usePrefs, useSignatures } from '../src/data/queries';
import { useConfig } from '../src/data/queries-triage';
import { leaveSession, useSession } from '../src/data/session';
import { goBack } from '../src/nav/back';
import { authenticate, loadLockPref, lockAvailable, saveLockPref } from '../src/native/lock';
import { setHideContent } from '../src/native/push';
import { AFTER_SEND, FEED_EXPIRE, RECORDS_EXPIRE, SCOPE, START, SWEEP_AT, UNDO_SECONDS, readPrefs, valueLabel, type Option } from '../src/settings/settings-core';
import { gutter, useTheme, type ThemePref } from '../src/theme';
import { Bar } from '../src/ui/Bar';
import { ScreenTitle } from '../src/ui/ScreenTitle';
import { Button } from '../src/ui/Button';
import { Hairline } from '../src/ui/Hairline';
import { Sheet, SheetItem } from '../src/ui/Sheet';
import { T } from '../src/ui/T';

const THEMES: Option<ThemePref>[] = [['system', 'Match the phone'], ['light', 'Paper'], ['dark', 'Ink']];
const native = Platform.OS !== 'web';

function Group({ title, children }: { title: string; children: ReactNode }) {
  const { c } = useTheme();
  return (
    <View style={{ marginTop: 22 }}>
      <T v="eyebrow" c="mut" accessibilityRole="header" style={{ paddingHorizontal: gutter + 6, paddingBottom: 6 }}>{title}</T>
      <View style={{ marginHorizontal: gutter - 6, borderRadius: 18, backgroundColor: c.card, borderWidth: 1, borderColor: c.edge, overflow: 'hidden' }}>
        {children}
      </View>
    </View>
  );
}

function Item({ label, value, sub, onPress, last, right, selected }: {
  selected?: boolean; label: string; value?: string; sub?: string; onPress?: () => void; last?: boolean; right?: ReactNode;
}) {
  const { c } = useTheme();
  const body = (
    <View style={{ minHeight: 52, paddingHorizontal: 16, paddingVertical: 8, flexDirection: 'row', alignItems: 'center', gap: 12 }}>
      <View style={{ flex: 1 }}>
        <T v="row1">{label}</T>
        {sub ? <T v="small" c="mut">{sub}</T> : null}
      </View>
      {value ? <T v="meta" c="mut">{value}</T> : null}
      {right}
    </View>
  );
  return (
    <>
      {onPress ? (
        <Pressable onPress={onPress} accessibilityRole="button" accessibilityLabel={value ? `${label}, ${value}` : label}
          accessibilityState={selected === undefined ? undefined : { selected }}
          style={({ pressed }) => ({ backgroundColor: pressed ? c.line : 'transparent' })}>{body}</Pressable>
      ) : body}
      {last ? null : <Hairline inset={16} />}
    </>
  );
}

function Toggle({ label, sub, value, onChange, last }: { label: string; sub?: string; value: boolean; onChange: (v: boolean) => void; last?: boolean }) {
  const { c } = useTheme();
  return (
    <Item label={label} sub={sub} last={last}
      right={<Switch value={value} onValueChange={onChange} accessibilityRole="switch" accessibilityLabel={label} trackColor={{ true: c.acc, false: c.line2 }} />} />
  );
}

type Picker = 'after_send' | 'start' | 'undo' | 'feed_expire' | 'records_expire' | 'sweep_at' | null;

export default function Settings() {
  const { c, pref, setPref } = useTheme();
  const api = useApi();
  const session = useSession();
  const prefsQ = usePrefs();
  const sigs = useSignatures();
  const config = useConfig();
  const prefs = readPrefs((prefsQ.data ?? {}) as Record<string, unknown>);
  const [picker, setPicker] = useState<Picker>(null);
  const [scope, setScope] = useState<'important' | 'all'>('important');
  const [hide, setHide] = useState(false);
  const [lock, setLock] = useState(false);
  const [lockOk, setLockOk] = useState(false);
  const [note, setNote] = useState('');

  useEffect(() => { if (config.data?.notify_scope) setScope(config.data.notify_scope); }, [config.data?.notify_scope]);
  useEffect(() => { void AsyncStorage.getItem('kmail.hideContent').then((v) => { if (v === '1') setHide(true); }).catch(() => {}); }, []);
  useEffect(() => { void loadLockPref().then(setLock); void lockAvailable().then(setLockOk); }, []);

  const demo = session.mode?.kind === 'demo';
  const server = session.mode?.kind === 'server' ? session.mode.base.replace(/^https?:\/\//, '') : '';

  const savePref = async (p: Parameters<typeof api.prefsPut>[0]) => {
    setPicker(null);
    try { await api.prefsPut(p); haptics.success(); setNote(''); } catch { haptics.warning(); setNote('Could not save. Try again.'); }
    invalidate('prefs');
  };
  const saveScope = async (s: 'important' | 'all') => {
    const prev = scope;
    setScope(s);
    try { await api.device.put({ scope: s }); haptics.success(); } catch { setScope(prev); haptics.warning(); }
    invalidate('config');
  };
  const toggleHide = async (v: boolean) => {
    setHide(v);
    try { await setHideContent(v); await AsyncStorage.setItem('kmail.hideContent', v ? '1' : '0'); } catch { setHide(!v); haptics.warning(); }
  };
  const toggleLock = async (v: boolean) => {
    if (v && !(await authenticate())) return;
    setLock(v);
    await saveLockPref(v);
  };

  const options: Record<Exclude<Picker, null>, { title: string; items: readonly Option<string>[]; cur: string; pick: (k: string) => void }> = {
    after_send: { title: 'After send', items: AFTER_SEND, cur: prefs.after_send, pick: (k) => void savePref({ after_send: k as 'stay' }) },
    start: { title: 'Start view', items: START, cur: prefs.start, pick: (k) => void savePref({ start: k }) },
    undo: {
      title: 'Undo send', items: UNDO_SECONDS.map((n) => [String(n), `${n} seconds`] as const), cur: String(prefs.undo_seconds),
      pick: (k) => void savePref({ undo_seconds: Number(k) }),
    },
    feed_expire: { title: 'Unread Feed to Done', items: FEED_EXPIRE, cur: prefs.feed_expire_days, pick: (k) => void savePref({ feed_expire_days: Number(k) }) },
    records_expire: { title: 'Unread Records to Done', items: RECORDS_EXPIRE, cur: prefs.records_expire_days, pick: (k) => void savePref({ records_expire_days: Number(k) }) },
    sweep_at: {
      title: 'Daily Sweep reminder', items: SWEEP_AT, cur: prefs.sweep_at,
      pick: (k) => void savePref({ sweep_at: k, tzo: new Date().getTimezoneOffset() }),
    },
  };
  const pk = picker ? options[picker] : null;

  return (
    <View style={{ flex: 1, backgroundColor: c.bg }}>
      <Bar onBack={() => goBack('/today')} />
      <ScrollView contentContainerStyle={{ paddingBottom: 48 }}>
        <ScreenTitle title="Settings" />
        <Group title="Account">
          <Item label={demo ? 'Demo mail' : session.meta?.name || server} sub={demo ? 'Sample data on this phone. Actions reset on restart.' : server} />
          <Item label="This phone" value={demo ? 'Demo' : 'Paired'} last />
        </Group>

        <Group title="Notifications">
          {native ? <>
            {SCOPE.map(([k, l]) => (
              <Item key={k} label={l} onPress={() => void saveScope(k as 'important' | 'all')}
                selected={scope === k} right={<T v="ui" c="accText">{scope === k ? '✓' : ''}</T>} />
            ))}
            <Toggle label="Hide content" sub="Notifications say only “New mail”." value={hide} onChange={(v) => void toggleHide(v)} last />
          </> : <Item label="On the phone app" sub="Notifications are set on the phone." last />}
        </Group>

        <Group title="Mail">
          <Item label="After send" value={valueLabel(AFTER_SEND, prefs.after_send)} onPress={() => setPicker('after_send')} />
          <Item label="Start view" value={valueLabel(START, prefs.start)} onPress={() => setPicker('start')} />
          <Item label="Undo send" value={`${prefs.undo_seconds} seconds`} onPress={() => setPicker('undo')} last />
        </Group>
        <Group title="Inbox zero">
          <Item label="Unread Feed to Done" value={valueLabel(FEED_EXPIRE, prefs.feed_expire_days)} onPress={() => setPicker('feed_expire')} />
          <Item label="Unread Records to Done" value={valueLabel(RECORDS_EXPIRE, prefs.records_expire_days)} onPress={() => setPicker('records_expire')} />
          <Item label="Daily Sweep reminder" value={valueLabel(SWEEP_AT, prefs.sweep_at)}
            sub={native ? undefined : 'Sent to the phone app'} onPress={() => setPicker('sweep_at')} last />
        </Group>
        {note ? <T v="small" c="bad" accessibilityRole="alert" style={{ paddingHorizontal: gutter + 6, paddingTop: 6 }}>{note}</T> : null}

        <Group title="Signatures">
          {(sigs.data?.items ?? []).map((s, i, a) => (
            <Item key={s.addr} label={s.addr} sub={s.markdown ? s.markdown.split('\n')[0] : 'No signature'}
              onPress={() => router.push({ pathname: '/signature', params: { addr: s.addr } } as never)} last={i === a.length - 1} />
          ))}
          {sigs.data && !sigs.data.items.length ? <Item label="No sending addresses" last /> : null}
        </Group>

        <Group title="Look">
          {THEMES.map(([k, l], i) => (
            <Item key={k} label={l} onPress={() => setPref(k)} last={i === THEMES.length - 1}
              selected={pref === k} right={<T v="ui" c="accText">{pref === k ? '✓' : ''}</T>} />
          ))}
        </Group>

        <Group title="Lock">
          {native ? (
            <Toggle label="Face ID" sub={lockOk ? 'Ask when the app opens.' : 'Not available on this phone.'} value={lock}
              onChange={(v) => void toggleLock(v)} last />
          ) : <Item label="On the phone app" sub="The lock is set on the phone." last />}
        </Group>

        <View style={{ paddingHorizontal: gutter, paddingTop: 28 }}>
          <Button kind="danger" wide label={demo ? 'Leave the demo' : 'Disconnect this phone'} onPress={() => { void leaveSession(session); }} />
        </View>
      </ScrollView>
      <Sheet visible={!!pk} onClose={() => setPicker(null)} title={pk?.title}>
        {pk ? <View>{pk.items.map(([k, l]) => <SheetItem key={k} label={l} selected={pk.cur === k} onPress={() => pk.pick(k)} />)}</View> : null}
      </Sheet>
    </View>
  );
}

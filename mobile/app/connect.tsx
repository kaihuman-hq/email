// Connect (pairing link `kmail://pair?s=&c=`, the in-app scanner, a pasted link). Outside both
// Stack.Protected groups: opens paired or not. Checks GET /meta (api 1), shows the host and pairs
// only after the "Connect" tap; replacing a session (another server, the demo) asks first.
// Web export: the link is for the phone app, so this page reads no query. Never logs the URL.
import { useEffect, useMemo, useState } from 'react';
import { Alert, Platform, View } from 'react-native';
import Animated from 'react-native-reanimated';
import { useSafeAreaInsets } from 'react-native-safe-area-context';
import { router, useLocalSearchParams } from 'expo-router';
import { ApiFailure, httpApi } from '../src/api/http';
import type { Meta } from '../src/api/types';
import { useSession } from '../src/data/session';
import { connectPlan, parseConnect, type ConnectPlan } from '../src/native/pair-core';
import { enter, gutter, useTheme } from '../src/theme';
import { Button } from '../src/ui/Button';
import { T } from '../src/ui/T';

function words(e: unknown): string {
  if (e instanceof ApiFailure) {
    if (e.status === 0) return 'No mail server answers at this address.';
    if (e.status === 429) return 'Too many tries. Wait a minute, then try again.';
    if (e.code === 'bad_code' || e.status === 400) return 'This code has expired, make a new one.';
    if (e.status === 404) return 'This server has no app access. Update it, then try again.';
    return e.message || 'Something went wrong. Try again.';
  }
  return e instanceof Error && e.message ? e.message : 'Something went wrong. Try again.';
}

const hostOf = (base: string) => base.replace(/^https?:\/\//, '');

function Page({ eyebrow, title, body, children }: { eyebrow?: string; title: string; body?: string; children?: React.ReactNode }) {
  const { c, reduceMotion } = useTheme();
  const insets = useSafeAreaInsets();
  return (
    <View style={{ flex: 1, backgroundColor: c.bg, paddingTop: insets.top, paddingBottom: insets.bottom + 20, paddingHorizontal: gutter + 6 }}>
      <Animated.View entering={enter(reduceMotion)} style={{ flex: 1, justifyContent: 'center', gap: 14 }}>
        {eyebrow ? <T v="eyebrow" c="mut">{eyebrow}</T> : null}
        <T v="title" accessibilityRole="header">{title}</T>
        {body ? <T v="body" c="mut">{body}</T> : null}
      </Animated.View>
      <View style={{ gap: 10 }}>{children}</View>
    </View>
  );
}

function WebNote() {
  const { mode } = useSession();
  return (
    <Page title="Open this link on your phone" body="The pairing link is for the kaihuman Mail app. On the phone, point the Camera at the code on the Security page.">
      <Button kind="plain" wide label={mode ? 'Back to mail' : 'Connect here instead'} onPress={() => router.replace(mode ? '/today' : '/pair')} />
    </Page>
  );
}

function NativeConnect() {
  const params = useLocalSearchParams<{ s?: string; c?: string }>();
  const input = useMemo(() => parseConnect(params.s, params.c), [params.s, params.c]);
  const session = useSession();
  const [meta, setMeta] = useState<Meta | null>(null);
  const [error, setError] = useState('');
  const [busy, setBusy] = useState(false);
  const current = !session.mode ? null : session.mode.kind === 'demo' ? { kind: 'demo' as const } : { kind: 'server' as const, base: session.mode.base };
  // Decided once per link: the plan must not flip to "same_server" after this screen paired.
  const [plan] = useState<ConnectPlan | null>(() => (input ? connectPlan(input, current) : null));

  useEffect(() => {
    if (!input || plan === 'same_server') return;
    let live = true;
    httpApi({ base: input.baseUrl }).meta()
      .then((m) => { if (!live) return; if (m.api === 1) setMeta(m); else setError('This server speaks another API version.'); })
      .catch((e) => { if (live) setError(words(e)); });
    return () => { live = false; };
  }, [input, plan]);

  const typeIt = () => router.replace(session.mode ? '/today' : '/pair');

  if (!input || !plan) {
    return (
      <Page title="This code cannot be used" body="The link is incomplete, or its server is not on https. Make a new code on the Security page, or type the address and code.">
        <Button kind="accent" wide label={session.mode ? 'Back to mail' : 'Type it instead'} onPress={typeIt} />
      </Page>
    );
  }
  const host = hostOf(input.baseUrl);
  if (plan === 'same_server') {
    return (
      <Page eyebrow="Already connected" title={host} body="This phone already reads mail from this server. The code was not used.">
        <Button kind="accent" wide label="Done" onPress={() => router.replace('/today')} />
      </Page>
    );
  }

  const pair = async () => {
    setBusy(true); setError('');
    try {
      await session.connectServer(input.baseUrl, input.code, { replace: plan !== 'fresh' });
      router.replace('/onboarding/notify');
    } catch (e) {
      setError(words(e));
      setBusy(false);
    }
  };
  const confirm = () => {
    if (plan === 'fresh') { void pair(); return; }
    const from = current?.kind === 'server' ? hostOf(current.base) : '';
    Alert.alert(
      plan === 'demo' ? 'Leave the demo?' : 'Replace the connection?',
      plan === 'demo' ? `Leave the demo and connect to ${host}?` : `Replace the connection to ${from} with ${host}?`,
      [
        { text: 'Cancel', style: 'cancel' },
        { text: plan === 'demo' ? 'Leave and connect' : 'Replace', style: 'destructive', onPress: () => { void pair(); } },
      ],
    );
  };

  return (
    <Page eyebrow="Connect this phone" title={host}
      body={meta ? `${meta.name} · reads and sends your mail on this phone.` : error ? undefined : 'Checking the server…'}>
      {error ? <T v="meta" c="bad" accessibilityLiveRegion="polite">{error}</T> : null}
      <Button kind="accent" wide label={busy ? 'Connecting…' : 'Connect'} disabled={!meta || busy} onPress={confirm} />
      {error ? <Button kind="plain" wide label={session.mode ? 'Back to mail' : 'Type it instead'} onPress={typeIt} /> : null}
    </Page>
  );
}

export default function Connect() {
  return Platform.OS === 'web' ? <WebNote /> : <NativeConnect />;
}

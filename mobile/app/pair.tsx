// Pair (first run): serif promise, then "Connect to my server" (address -> 8-character code) or the demo.
import { useState } from 'react';
import { KeyboardAvoidingView, Platform, ScrollView, TextInput, View } from 'react-native';
import Animated from 'react-native-reanimated';
import { useSafeAreaInsets } from 'react-native-safe-area-context';
import { router } from 'expo-router';
import { useSession } from '../src/data/session';
import { ApiFailure } from '../src/api/http';
import { enter, gutter, useTheme } from '../src/theme';
import { Bar } from '../src/ui/Bar';
import { Button } from '../src/ui/Button';
import { PairScan, canScan } from '../src/native/pair-scan';
import { parseManual } from '../src/native/pair-core';
import { T } from '../src/ui/T';

type Step = 'start' | 'address' | 'code' | 'scan';

const after = () => router.replace((Platform.OS === 'web' ? '/today' : '/onboarding/notify') as never);

function words(e: unknown, step: Step): string {
  if (e instanceof ApiFailure) {
    if (e.status === 0) return 'No mail server answers at this address.';
    if (e.status === 429) return 'Too many tries. Wait a minute, then try again.';
    if (step === 'code' && (e.code === 'bad_code' || e.status === 400)) return 'This code has expired, make a new one.';
    if (e.status === 404) return 'This server has no app access. Update it, then try again.';
    return e.message || 'Something went wrong. Try again.';
  }
  if (e instanceof Error && e.message) return e.message;
  return 'No mail server answers at this address.';
}

function Field({ value, onChange, placeholder, label, code, onSubmit }: {
  value: string; onChange: (v: string) => void; placeholder: string; label: string; code?: boolean; onSubmit: () => void;
}) {
  const { c, t } = useTheme();
  const [focus, setFocus] = useState(false);
  return (
    <View style={{ gap: 8 }}>
      <T v="eyebrow" c="mut">{label}</T>
      <TextInput
        value={value}
        onChangeText={onChange}
        placeholder={placeholder}
        placeholderTextColor={c.line2}
        autoFocus
        autoCapitalize={code ? 'characters' : 'none'}
        autoCorrect={false}
        keyboardType={code ? 'default' : 'url'}
        maxLength={code ? 8 : 200}
        returnKeyType="go"
        onSubmitEditing={onSubmit}
        onFocus={() => setFocus(true)}
        onBlur={() => setFocus(false)}
        accessibilityLabel={label}
        style={[code ? { ...t.title, letterSpacing: 6, fontFamily: 'Newsreader_400Regular' } : t.headline, {
          color: c.fg, paddingVertical: 10, borderBottomWidth: 1, borderBottomColor: focus ? c.acc : c.line2,
          ...(Platform.OS === 'web' ? { outlineStyle: 'none' } as object : null),
        }]}
      />
    </View>
  );
}

export default function Pair() {
  const { c, reduceMotion } = useTheme();
  const insets = useSafeAreaInsets();
  const session = useSession();
  const [step, setStep] = useState<Step>('start');
  const [base, setBase] = useState(session.defaultBase ?? '');
  const [code, setCode] = useState('');
  const [name, setName] = useState('');
  const [error, setError] = useState('');
  const [busy, setBusy] = useState(false);

  const go = (s: Step) => { setError(''); setStep(s); };

  const demo = async () => {
    setBusy(true);
    try { await session.connectDemo(); router.replace('/today'); } finally { setBusy(false); }
  };
  const check = async () => {
    if (!base.trim()) return;
    setBusy(true); setError('');
    try { const m = await session.checkServer(base); setName(m.name); go('code'); }
    catch (e) { setError(words(e, 'address')); }
    finally { setBusy(false); }
  };
  const pair = async () => {
    if (code.trim().length < 8) { setError('The code has 8 characters.'); return; }
    setBusy(true); setError('');
    const p = parseManual(base, code);
    try { await session.connectServer(p?.baseUrl ?? base, p?.code ?? code); after(); }
    catch (e) { setError(words(e, 'code')); }
    finally { setBusy(false); }
  };

  if (step === 'start') {
    return (
      <View style={{ flex: 1, backgroundColor: c.bg, paddingTop: insets.top, paddingBottom: insets.bottom + 20, paddingHorizontal: gutter + 6 }}>
        <Animated.View entering={enter(reduceMotion)} style={{ flex: 1, justifyContent: 'center', gap: 22 }}>
          <View style={{ width: 32, height: 1, backgroundColor: c.fg }} />
          <T v="display" style={{ fontSize: 46, lineHeight: 52 }} accessibilityRole="header">
            {'Your mail,\nyour server.'}
          </T>
          <T v="body" c="mut" style={{ maxWidth: 300 }}>
            A quiet reader for the mail you keep yourself. Nothing in between.
          </T>
        </Animated.View>
        <Animated.View entering={enter(reduceMotion, 2)} style={{ gap: 10 }}>
          <Button kind="accent" wide label="Connect to my server" onPress={() => go('address')} />
          {canScan ? <Button kind="plain" wide label="Scan the code" onPress={() => go('scan')} /> : null}
          <Button kind="plain" wide label="Try the demo" onPress={demo} disabled={busy} />
        </Animated.View>
      </View>
    );
  }

  if (step === 'scan') {
    return (
      <PairScan
        onCancel={() => go('address')}
        onScan={async (p) => {
          setBusy(true); setError('');
          try { await session.connectServer(p.baseUrl, p.code); after(); }
          catch (e) { setError(words(e, 'code')); setBase(p.baseUrl); go('code'); }
          finally { setBusy(false); }
        }}
      />
    );
  }
  const isAddress = step === 'address';
  return (
    <KeyboardAvoidingView behavior={Platform.OS === 'ios' ? 'padding' : undefined} style={{ flex: 1, backgroundColor: c.bg }}>
      <Bar onBack={() => go(isAddress ? 'start' : 'address')} />
      <ScrollView keyboardShouldPersistTaps="handled" contentContainerStyle={{ paddingHorizontal: gutter + 6, paddingTop: 28, gap: 28, paddingBottom: insets.bottom + 24 }}>
        <Animated.View key={step} entering={enter(reduceMotion)} style={{ gap: 12 }}>
          <T v="eyebrow" c="mut">{isAddress ? 'Step 1 of 2' : `Step 2 of 2 · ${name || 'your server'}`}</T>
          <T v="title" accessibilityRole="header">{isAddress ? 'Where does your mail live?' : 'Enter the code'}</T>
          <T v="body" c="mut">
            {isAddress
              ? 'The address you open in the browser. https is added for you.'
              : 'On the web, open Security and choose “Add a phone”. The code has 8 characters and lasts 10 minutes.'}
          </T>
        </Animated.View>
        {isAddress
          ? <Field label="Server address" placeholder="mail.example.com" value={base} onChange={setBase} onSubmit={check} />
          : <Field label="Code" placeholder="ABCD1234" code value={code} onChange={(v) => setCode(v.toUpperCase())} onSubmit={pair} />}
        {error ? <T v="meta" c="bad" accessibilityLiveRegion="polite">{error}</T> : null}
        <Button kind="accent" wide label={busy ? 'Checking…' : isAddress ? 'Continue' : 'Connect'}
          disabled={busy || (isAddress ? !base.trim() : code.trim().length === 0)} onPress={isAddress ? check : pair} />
      </ScrollView>
    </KeyboardAvoidingView>
  );
}

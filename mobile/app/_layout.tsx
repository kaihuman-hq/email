// Root: providers, then one headerless Stack. No session -> Pair; a session -> Today.
import { useEffect } from 'react';
import { Stack } from 'expo-router';
import { StatusBar } from 'expo-status-bar';
import { View } from 'react-native';
import { GestureHandlerRootView } from 'react-native-gesture-handler';
import { SafeAreaProvider } from 'react-native-safe-area-context';
import { ThemeProvider, useTheme } from '../src/theme';
import { SessionProvider, useSession } from '../src/data/session';
import { DataProvider, useHome, useLive, useOutbox } from '../src/data/queries';
import { Frame } from '../src/ui/Frame';
import { Overlays } from '../src/actions/Overlays';
import { setBadge } from '../src/native/push';
import { badgeFrom } from '../src/native/push-core';
import { useThemePref } from '../src/data/prefs';
import { shareCredentials, writeFromHome } from '../src/widgets/share';

function Live() {
  useLive();
  useOutbox();
  const home = useHome();
  // Badge = Screener + Needs answer (the server's push badge counts the same threads).
  const badge = badgeFrom(home.data);
  useEffect(() => { if (badge !== undefined) void setBadge(badge).catch(() => {}); }, [badge]);
  // iOS widgets: a fresh snapshot on every Home answer, the server + token for their own fetch.
  useEffect(() => { if (home.data) writeFromHome(home.data); }, [home.data]);
  const { mode } = useSession();
  useEffect(() => { void shareCredentials(mode?.kind === 'server' ? { base: mode.base, token: mode.token } : null); }, [mode]);
  return null;
}

function Nav() {
  const { ready, mode } = useSession();
  const { c, scheme, reduceMotion } = useTheme();
  if (!ready) return <View style={{ flex: 1, backgroundColor: c.bg }} />;
  const paired = !!mode;
  return (
    <>
      <StatusBar style={scheme === 'dark' ? 'light' : 'dark'} />
      {paired ? <Live /> : null}
      <Stack screenOptions={{
        headerShown: false,
        contentStyle: { backgroundColor: c.bg },
        animation: reduceMotion ? 'fade' : 'default',
      }}>
        <Stack.Screen name="index" />
        {/* Pairing link (kmail://pair?s=&c=, see +native-intent.tsx): opens paired or not. */}
        <Stack.Screen name="connect" options={{ animation: 'fade' }} />
        <Stack.Protected guard={!paired}>
          <Stack.Screen name="pair" options={{ animation: 'fade' }} />
        </Stack.Protected>
        <Stack.Protected guard={paired}>
          <Stack.Screen name="today" options={{ animation: 'fade' }} />
          <Stack.Screen name="list" options={{ animation: 'fade' }} />
          <Stack.Screen name="stack" />
          <Stack.Screen name="thread/[id]" />
          <Stack.Screen name="attachment" />
          <Stack.Screen name="search" options={{ animation: 'fade' }} />
          <Stack.Screen name="settings" />
          <Stack.Screen name="compose" options={{ presentation: 'modal' }} />
          <Stack.Screen name="screener" />
          <Stack.Screen name="clear" />
          <Stack.Screen name="zero" options={{ animation: 'fade' }} />
          <Stack.Screen name="onboarding/notify" options={{ animation: 'fade' }} />
          <Stack.Screen name="onboarding/lock" options={{ animation: 'fade' }} />
          {['activity', 'projects', 'project', 'labels', 'rules', 'outbox', 'calendar', 'signature', 'sweep'].map((n) => <Stack.Screen key={n} name={n} />)}
        </Stack.Protected>
      </Stack>
      {/* The undo pill and the sheet hosts mount once, in Overlays (src/actions/Overlays.tsx). */}
      {paired ? <Overlays /> : null}
    </>
  );
}

function Themed() {
  const [pref, setPref] = useThemePref();
  return (
    <ThemeProvider pref={pref} setPref={setPref}>
      <SessionProvider>
        <DataProvider>
          <NativeGate>
            <Frame><Nav /></Frame>
          </NativeGate>
        </DataProvider>
      </SessionProvider>
    </ThemeProvider>
  );
}
import { NativeGate } from '../src/native/Gate';

export default function RootLayout() {
  return (
    <GestureHandlerRootView style={{ flex: 1 }}>
      <SafeAreaProvider>
        <Themed />
      </SafeAreaProvider>
    </GestureHandlerRootView>
  );
}

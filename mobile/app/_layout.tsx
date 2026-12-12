// Root: providers, then one headerless Stack. No session -> Pair; a session -> Today.
import { Stack } from 'expo-router';
import { StatusBar } from 'expo-status-bar';
import { View } from 'react-native';
import { GestureHandlerRootView } from 'react-native-gesture-handler';
import { SafeAreaProvider } from 'react-native-safe-area-context';
import { ThemeProvider, useTheme } from '../src/theme';
import { SessionProvider, useSession } from '../src/data/session';
import { DataProvider, useLive } from '../src/data/queries';
import { useThemePref } from '../src/data/prefs';

function Live() {
  useLive();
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
      {/* WP-N: notification listener / lock gate go here (inside the session, around the Stack). */}
      <Stack screenOptions={{
        headerShown: false,
        contentStyle: { backgroundColor: c.bg },
        animation: reduceMotion ? 'fade' : 'default',
      }}>
        <Stack.Screen name="index" />
        <Stack.Protected guard={!paired}>
          <Stack.Screen name="pair" options={{ animation: 'fade' }} />
        </Stack.Protected>
        <Stack.Protected guard={paired}>
          <Stack.Screen name="today" options={{ animation: 'fade' }} />
          <Stack.Screen name="list" options={{ animation: 'fade' }} />
          <Stack.Screen name="stack" />
          <Stack.Screen name="thread/[id]" />
          <Stack.Screen name="search" options={{ animation: 'fade' }} />
          <Stack.Screen name="settings" options={{ presentation: 'transparentModal', animation: 'none', contentStyle: { backgroundColor: 'transparent' } }} />
          <Stack.Screen name="compose" options={{ presentation: 'modal' }} />
          <Stack.Screen name="screener" />
          <Stack.Screen name="clear" />
          <Stack.Screen name="zero" options={{ animation: 'fade' }} />
        </Stack.Protected>
      </Stack>
    </>
  );
}

function Themed() {
  const [pref, setPref] = useThemePref();
  return (
    <ThemeProvider pref={pref} setPref={setPref}>
      <SessionProvider>
        <DataProvider>
          {/* WP-N: <PushProvider> wraps Nav here. */}
          <Nav />
        </DataProvider>
      </SessionProvider>
    </ThemeProvider>
  );
}

export default function RootLayout() {
  return (
    <GestureHandlerRootView style={{ flex: 1 }}>
      <SafeAreaProvider>
        <Themed />
      </SafeAreaProvider>
    </GestureHandlerRootView>
  );
}

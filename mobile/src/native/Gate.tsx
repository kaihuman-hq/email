// Root gate: Face ID cover + notification tap routing (tap waits behind the lock). Native only.
import { useEffect, useRef, useState, type ReactNode } from 'react';
import { Platform, Pressable, Text, View } from 'react-native';
import { router } from 'expo-router';
import { loadLockPref, useLock } from './lock';
import { pendingRoute } from './lock-core';
import { listenForTaps } from './push';

export function NativeGate({ children }: { children: ReactNode }) {
  return Platform.OS === 'web' ? <>{children}</> : <Impl>{children}</Impl>;
}

function Impl({ children }: { children: ReactNode }) {
  // null = pref not read yet: cover the app and hold taps until known.
  const [lockOn, setLockOn] = useState<boolean | null>(null);
  const { locked, unlock } = useLock(lockOn === true);
  const hold = lockOn === null || locked;
  const waiting = useRef<string | null>(null);
  const holdRef = useRef(hold);
  holdRef.current = hold;
  useEffect(() => { void loadLockPref().then(setLockOn, () => setLockOn(false)); }, []);
  useEffect(() => listenForTaps((route) => {
    const p = pendingRoute({ enabled: true, backgroundedAt: null, locked: holdRef.current }, route);
    if (p.now) router.push(p.now as never);
    else waiting.current = p.later;
  }), []);
  useEffect(() => {
    if (!hold && waiting.current) { router.push(waiting.current as never); waiting.current = null; }
  }, [hold]);
  return (
    <>
      {children}
      {hold ? (
        <View accessibilityViewIsModal style={{ position: 'absolute', top: 0, left: 0, right: 0, bottom: 0, backgroundColor: '#F4EFE4', alignItems: 'center', justifyContent: 'center' }}>
          {locked ? <Pressable accessibilityRole="button" onPress={unlock}><Text style={{ fontSize: 18 }}>Unlock</Text></Pressable> : null}
        </View>
      ) : null}
    </>
  );
}

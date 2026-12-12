// Root gate: Face ID cover + notification tap routing (tap waits behind the lock). Native only.
import { useEffect, useRef, useState, type ReactNode } from 'react';
import { Platform, Pressable, Text, View } from 'react-native';
import { router } from 'expo-router';
import { loadLockPref, useLock } from './lock';
import { pendingRoute } from './lock-core';
import { listenForTaps } from './push';

export function NativeGate({ children }: { children: ReactNode }) {
  if (Platform.OS === 'web') return <>{children}</>;
  const [lockOn, setLockOn] = useState(false);
  const { locked, unlock } = useLock(lockOn);
  const waiting = useRef<string | null>(null);
  const lockedRef = useRef(locked);
  lockedRef.current = locked;
  useEffect(() => { void loadLockPref().then(setLockOn); }, []);
  useEffect(() => listenForTaps((route) => {
    const p = pendingRoute({ enabled: true, backgroundedAt: null, locked: lockedRef.current }, route);
    if (p.now) router.push(p.now as never);
    else waiting.current = p.later;
  }), []);
  useEffect(() => {
    if (!locked && waiting.current) { router.push(waiting.current as never); waiting.current = null; }
  }, [locked]);
  return (
    <>
      {children}
      {locked ? (
        <View accessibilityViewIsModal style={{ position: 'absolute', inset: 0, backgroundColor: '#F4EFE4', alignItems: 'center', justifyContent: 'center' }}>
          <Pressable accessibilityRole="button" onPress={unlock}><Text style={{ fontSize: 18 }}>Unlock</Text></Pressable>
        </View>
      ) : null}
    </>
  );
}

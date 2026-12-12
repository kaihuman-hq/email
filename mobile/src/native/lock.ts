// Face ID / passcode gate (expo-local-authentication) + app-state policy. Native only.
import { useEffect, useRef, useState } from 'react';
import { AppState, Platform } from 'react-native';
import { initial, onBackground, onForeground, unlocked, type LockState } from './lock-core';

const native = Platform.OS !== 'web';

export async function lockAvailable(): Promise<boolean> {
  if (!native) return false;
  const L = require('expo-local-authentication') as typeof import('expo-local-authentication');
  return (await L.hasHardwareAsync()) && (await L.isEnrolledAsync());
}

/** Prompt once; true = unlocked. Falls back to the device passcode. */
export async function authenticate(): Promise<boolean> {
  if (!native) return true;
  const L = require('expo-local-authentication') as typeof import('expo-local-authentication');
  const r = await L.authenticateAsync({ promptMessage: 'Unlock kaihuman Mail', disableDeviceFallback: false });
  return r.success;
}

/** `locked` while the gate must cover the app. `unlock()` prompts. Lock pref: SecureStore `lock`. */
export function useLock(enabled: boolean): { locked: boolean; unlock: () => Promise<void> } {
  const [s, setS] = useState<LockState>(() => initial(enabled && native));
  const ref = useRef(s);
  ref.current = s;
  useEffect(() => { setS(initial(enabled && native)); }, [enabled]);
  useEffect(() => {
    if (!native) return;
    const sub = AppState.addEventListener('change', (st) => {
      const now = Date.now();
      if (st === 'active') setS((cur) => onForeground(cur, now));
      else if (st === 'background') setS((cur) => onBackground(cur, now));
    });
    return () => sub.remove();
  }, []);
  const unlock = async () => { if (await authenticate()) setS((c) => unlocked(c)); };
  useEffect(() => { if (s.locked) void unlock(); }, [s.locked]);
  return { locked: s.locked, unlock };
}

const KEY = 'lock';
export async function loadLockPref(): Promise<boolean> {
  if (!native) return false;
  const S = require('expo-secure-store') as typeof import('expo-secure-store');
  return (await S.getItemAsync(KEY)) === '1';
}
export async function saveLockPref(on: boolean): Promise<void> {
  if (!native) return;
  const S = require('expo-secure-store') as typeof import('expo-secure-store');
  await S.setItemAsync(KEY, on ? '1' : '0');
}

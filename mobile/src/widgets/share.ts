// App -> iOS widget: the snapshot and the server base in the App Group, the Bearer token in the
// shared Keychain group (the widget fetches GET /api/v1/widget itself when the snapshot is old).
// iOS only: every call is a no-op elsewhere. Plan: docs/plans/mobile4-widgets.md.
import { Platform } from 'react-native';
import type { Home } from '../api/types';
import { APP_GROUP, KEYCHAIN_GROUP, KEYS, fromHome, type Snapshot } from './snapshot-core';

const ios = Platform.OS === 'ios';
const now = () => Math.floor(Date.now() / 1000);

function storage() {
  const { ExtensionStorage } = require('@bacons/apple-targets') as typeof import('@bacons/apple-targets');
  return { S: ExtensionStorage, s: new ExtensionStorage(APP_GROUP) };
}

let last = '';

/** Write the snapshot and reload the widgets (only when something but `at` changed). */
export function writeSnapshot(snap: Snapshot): void {
  if (!ios) return;
  const { at: _at, ...rest } = snap;
  const key = JSON.stringify(rest);
  if (key === last) return;
  last = key;
  try {
    const { S, s } = storage();
    s.set(KEYS.snapshot, JSON.stringify(snap));
    S.reloadWidget();
  } catch { /* no extension in this build */ }
}

export function writeFromHome(h: Home): void { writeSnapshot(fromHome(h, now())); }

/** Server base + token for the widget's own fetch; `null` removes both. */
export async function shareCredentials(c: { base: string; token: string } | null): Promise<void> {
  if (!ios) return;
  try {
    const { s } = storage();
    const S = await import('expo-secure-store');
    const opts = { accessGroup: await teamGroup(), keychainService: 'kmail.widget', keychainAccessible: S.AFTER_FIRST_UNLOCK };
    if (c) {
      s.set(KEYS.base, c.base);
      await S.setItemAsync(KEYS.token, c.token, opts);
    } else {
      s.remove(KEYS.base);
      await S.deleteItemAsync(KEYS.token, opts);
    }
  } catch { /* no keychain group in this build (simulator without entitlements) */ }
}

/** Leave / disconnect: nothing for the widget any more. */
export async function clearShared(): Promise<void> {
  if (!ios) return;
  last = '';
  await shareCredentials(null);
  try { const { S, s } = storage(); s.remove(KEYS.snapshot); S.reloadWidget(); } catch { /* none */ }
}

// Keychain access groups carry the team prefix ("ABCDE12345.com.kaihuman.mail.shared"); the app
// learns it from the build (app.json ios.appleTeamId, also used by the target plugin).
async function teamGroup(): Promise<string> {
  const C = (await import('expo-constants')).default;
  const team = (C.expoConfig?.ios as { appleTeamId?: string } | undefined)?.appleTeamId ?? '';
  return team ? `${team}.${KEYCHAIN_GROUP}` : KEYCHAIN_GROUP;
}

// Push registration, badge, tap routing. Native only: nothing here loads on web.
import { Platform } from 'react-native';
import { currentApi } from '../data/session';
import { apnsEnv, badgeValue, routeFromData } from './push-core';

const native = Platform.OS !== 'web';

/** Ask permission, fetch the APNs device token, send it to the server. Returns true when registered. */
export async function registerPush(opts: { hideContent?: boolean } = {}): Promise<boolean> {
  if (!native) return false;
  const N = require('expo-notifications') as typeof import('expo-notifications');
  const cur = await N.getPermissionsAsync();
  const granted = cur.granted || (await N.requestPermissionsAsync({ ios: { allowAlert: true, allowBadge: true, allowSound: true } })).granted;
  if (!granted) return false;
  const tok = await N.getDevicePushTokenAsync(); // raw APNs token (no Expo push service)
  await currentApi().device.put({
    apns_token: String(tok.data),
    apns_env: apnsEnv(__DEV__),
    ...(opts.hideContent === undefined ? {} : { hide_content: opts.hideContent }),
  });
  return true;
}

export async function setHideContent(hide: boolean): Promise<void> {
  if (!native) return;
  await currentApi().device.put({ hide_content: hide });
}

/** Badge = threads needing attention (`open` of the last actions / home answer). */
export async function setBadge(open: unknown): Promise<void> {
  if (!native) return;
  const N = require('expo-notifications') as typeof import('expo-notifications');
  await N.setBadgeCountAsync(badgeValue(open));
}

/**
 * Tap listener. `go(route)` is called with `/thread/<id>`; the caller holds it behind the lock.
 * Also handles the tap that cold-started the app. Returns an unsubscribe function.
 */
export function listenForTaps(go: (route: string) => void): () => void {
  if (!native) return () => {};
  const N = require('expo-notifications') as typeof import('expo-notifications');
  N.setNotificationHandler({
    handleNotification: async () => ({ shouldShowBanner: true, shouldShowList: true, shouldPlaySound: false, shouldSetBadge: true }),
  });
  const open = (r: import('expo-notifications').NotificationResponse | null) => {
    const route = r ? routeFromData(r.notification.request.content.data) : null;
    if (route) go(route);
  };
  open(N.getLastNotificationResponse());
  const sub = N.addNotificationResponseReceivedListener(open);
  return () => sub.remove();
}

/** Disconnect this phone: drop the token on the server. */
export async function unregisterPush(): Promise<void> {
  if (!native) return;
  await currentApi().device.del();
}

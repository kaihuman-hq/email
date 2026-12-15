// Haptics (R2 3.1): never the only signal, none for taps, scroll or tabs. No-ops on web.
import { Platform } from 'react-native';
import * as H from 'expo-haptics';

const on = Platform.OS === 'ios' || Platform.OS === 'android';
const safe = (f: () => Promise<void>) => { if (on) f().catch(() => {}); };

export const haptics = {
  /** A swipe passed the commit point (once per direction per gesture). */
  armed: () => safe(() => H.selectionAsync()),
  /** A swipe committed; a deck card landed. */
  commit: () => safe(() => H.impactAsync(H.ImpactFeedbackStyle.Light)),
  /** A cleared section, zero. */
  success: () => safe(() => H.notificationAsync(H.NotificationFeedbackType.Success)),
  /** An action failed. */
  warning: () => safe(() => H.notificationAsync(H.NotificationFeedbackType.Warning)),
};

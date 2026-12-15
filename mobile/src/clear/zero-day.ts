// "Zero shown today": the Zero screen shows once per local day, later clears end with a pill.
// Kept in memory, persisted best-effort (AsyncStorage; failures are ignored).
import AsyncStorage from '@react-native-async-storage/async-storage';

const KEY = 'zero-shown-day';
let day: string | null = null;

void (async () => {
  try {
    const v = await AsyncStorage.getItem(KEY);
    if (v && day === null) day = v;
  } catch { /* memory only */ }
})();

/** True when Zero was shown on `today` (YYYY-MM-DD, `localDay`). */
export function zeroShownToday(today: string): boolean {
  return day === today;
}

export function markZeroShown(today: string): void {
  day = today;
  AsyncStorage.setItem(KEY, today).catch(() => {});
}

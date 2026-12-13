// Web stand-in for Dynamic Type: `?fontScale=1.3` on the first URL (read once, kept for the session).
import { Platform } from 'react-native';

function read(): number {
  if (Platform.OS !== 'web' || typeof window === 'undefined') return 1;
  const v = Number(new URLSearchParams(window.location.search).get('fontScale'));
  return Number.isFinite(v) && v >= 0.8 && v <= 3 ? v : 1;
}

export const webFontScale = read();

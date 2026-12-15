// Esc (web) and the Android back button end selection while it is on.
import { useEffect } from 'react';
import { BackHandler, Platform } from 'react-native';

export function useExit(active: boolean, end: () => void) {
  useEffect(() => {
    if (!active) return;
    const sub = BackHandler.addEventListener('hardwareBackPress', () => { end(); return true; });
    let off: (() => void) | undefined;
    if (Platform.OS === 'web' && typeof window !== 'undefined') {
      const h = (e: KeyboardEvent) => { if (e.key === 'Escape') end(); };
      window.addEventListener('keydown', h);
      off = () => window.removeEventListener('keydown', h);
    }
    return () => { sub.remove(); off?.(); };
  }, [active, end]);
}

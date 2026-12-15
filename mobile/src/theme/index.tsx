// ThemeProvider: light / dark from the system or the pref, type scale, font scale, reduce motion.
// Fonts load here (splash held until they are in).
import { createContext, useContext, useEffect, useMemo, type ReactNode } from 'react';
import { Platform, useColorScheme, useWindowDimensions } from 'react-native';
import { useReducedMotion } from 'react-native-reanimated';
import { useFonts } from 'expo-font';
import * as SplashScreen from 'expo-splash-screen';
import { Inter_400Regular } from '@expo-google-fonts/inter/400Regular';
import { Inter_500Medium } from '@expo-google-fonts/inter/500Medium';
import { Inter_600SemiBold } from '@expo-google-fonts/inter/600SemiBold';
import { Newsreader_300Light } from '@expo-google-fonts/newsreader/300Light';
import { Newsreader_400Regular } from '@expo-google-fonts/newsreader/400Regular';
import { Newsreader_400Regular_Italic } from '@expo-google-fonts/newsreader/400Regular_Italic';
import { Newsreader_500Medium } from '@expo-google-fonts/newsreader/500Medium';
import { dark, light, type Palette } from './tokens';
import { scaled, type TypeScale } from './type';
import { webFontScale } from './scale';

export * from './tokens';
export { spring, softSpring, rowExit, listLayout, enter, fadeIn } from './motion';

SplashScreen.preventAutoHideAsync().catch(() => {});

export type ThemePref = 'system' | 'light' | 'dark';

export interface Theme {
  scheme: 'light' | 'dark';
  c: Palette;
  t: TypeScale;
  /** Effective font scale for layout decisions (OS scale on native, `?fontScale` on web). */
  fontScale: number;
  reduceMotion: boolean;
  pref: ThemePref;
  setPref: (p: ThemePref) => void;
}

const Ctx = createContext<Theme | null>(null);

const noop = () => {};

export function ThemeProvider({ pref = 'system', setPref = noop, children }: {
  pref?: ThemePref; setPref?: (p: ThemePref) => void; children: ReactNode;
}) {
  const system = useColorScheme();
  const dims = useWindowDimensions();
  const reduceMotion = useReducedMotion();
  const [loaded, error] = useFonts({
    Inter_400Regular, Inter_500Medium, Inter_600SemiBold,
    Newsreader_300Light, Newsreader_400Regular, Newsreader_400Regular_Italic, Newsreader_500Medium,
  });
  const ready = loaded || !!error;
  useEffect(() => { if (ready) SplashScreen.hideAsync().catch(() => {}); }, [ready]);

  const scheme: 'light' | 'dark' = pref === 'system' ? (system === 'dark' ? 'dark' : 'light') : pref;
  const osScale = Platform.OS === 'web' ? 1 : dims.fontScale || 1;
  const theme = useMemo<Theme>(() => ({
    scheme,
    c: scheme === 'dark' ? dark : light,
    t: scaled(webFontScale),
    fontScale: webFontScale * osScale,
    reduceMotion,
    pref,
    setPref,
  }), [scheme, osScale, reduceMotion, pref, setPref]);

  useEffect(() => {
    if (Platform.OS === 'web' && typeof document !== 'undefined') {
      document.documentElement.style.backgroundColor = theme.c.bg;
      document.documentElement.style.colorScheme = scheme;
    }
  }, [theme, scheme]);

  if (!ready) return null;
  return <Ctx.Provider value={theme}>{children}</Ctx.Provider>;
}

export function useTheme(): Theme {
  const t = useContext(Ctx);
  if (!t) throw new Error('useTheme outside ThemeProvider');
  return t;
}

// `?frame=1`: fake status bar and home indicator, fixed safe-area insets 47 / 34 (screenshots only).
import type { ReactNode } from 'react';
import { Text, View } from 'react-native';
import { SafeAreaInsetsContext } from 'react-native-safe-area-context';
import { useTheme } from '../theme';

const on = typeof location !== 'undefined' && /[?&]frame=1\b/.test(location.search + location.hash);
const insets = { top: 47, bottom: 34, left: 0, right: 0 };

function Chrome() {
  const { c } = useTheme();
  return (
    <>
      <View pointerEvents="none" style={{ position: 'absolute', top: 0, left: 0, right: 0, height: 47, flexDirection: 'row', justifyContent: 'space-between', alignItems: 'flex-end', paddingHorizontal: 34, paddingBottom: 8, zIndex: 9999 }}>
        <Text style={{ color: c.fg, fontSize: 15, fontWeight: '600' }}>9:41</Text>
        <View style={{ width: 120, height: 32, borderRadius: 16, backgroundColor: '#000', position: 'absolute', top: 11, left: '50%', marginLeft: -60 }} />
        <Text style={{ color: c.fg, fontSize: 13, fontWeight: '600' }}>5G ▮▮▮</Text>
      </View>
      <View pointerEvents="none" style={{ position: 'absolute', bottom: 8, left: '50%', marginLeft: -67, width: 134, height: 5, borderRadius: 3, backgroundColor: c.fg, opacity: 0.85, zIndex: 9999 }} />
    </>
  );
}

export function Frame({ children }: { children: ReactNode }) {
  if (!on) return <>{children}</>;
  return (
    <SafeAreaInsetsContext.Provider value={insets}>
      <View style={{ flex: 1 }}>
        {children}
        <Chrome />
      </View>
    </SafeAreaInsetsContext.Provider>
  );
}

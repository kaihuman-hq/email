// Widget preview (web export / dev / demo only): every iOS widget and family drawn with the RN
// stand-ins in src/widgets/Faces.tsx from fixture snapshots, light and dark, for screenshots.
// `?empty=1` shows the inbox-zero state. Not linked from the app.
import { Platform, ScrollView, Text, View } from 'react-native';
import { useLocalSearchParams } from 'expo-router';
import { useSafeAreaInsets } from 'react-native-safe-area-context';
import { dark, font, light, type Palette } from '../src/theme/tokens';
import { useSession } from '../src/data/session';
import { fixtureSnapshot, zeroSnapshot } from '../src/widgets/snapshot-core';
import {
  InboxCircular, InboxInline, InboxMedium, InboxRectangular, InboxSmall, TodayLarge, TodayMedium, ZeroCircular, ZeroSmall,
} from '../src/widgets/Faces';

function Label({ c, text }: { c: Palette; text: string }) {
  return <Text style={{ fontFamily: font.sansMedium, fontSize: 11, letterSpacing: 1.2, textTransform: 'uppercase', color: c.mut, marginTop: 18, marginBottom: 8 }}>{text}</Text>;
}

function Column({ c, name, empty }: { c: Palette; name: string; empty: boolean }) {
  const now = Math.floor(Date.now() / 1000);
  const s = empty ? zeroSnapshot(now) : fixtureSnapshot(now);
  return (
    <View testID={`widgets-${name}`} style={{ backgroundColor: c.bg, padding: 20, borderRadius: 28 }}>
      <Text style={{ fontFamily: font.serif, fontSize: 24, color: c.fg }}>{`Widgets · ${name}`}</Text>
      <Label c={c} text="Needs answer · small, medium" />
      <View style={{ flexDirection: 'row', gap: 16, flexWrap: 'wrap' }}>
        <View testID={`w-inbox-small-${name}`}><InboxSmall c={c} s={s} /></View>
        <View testID={`w-zero-small-${name}`}><ZeroSmall c={c} s={s} /></View>
      </View>
      <View style={{ height: 16 }} />
      <View testID={`w-inbox-medium-${name}`}><InboxMedium c={c} s={s} now={now} /></View>
      <Label c={c} text="Today · medium, large" />
      <View testID={`w-today-medium-${name}`}><TodayMedium c={c} s={s} now={now} /></View>
      <View style={{ height: 16 }} />
      <View testID={`w-today-large-${name}`}><TodayLarge c={c} s={s} now={now} /></View>
      <Label c={c} text="Lock Screen" />
      <View testID={`w-lock-${name}`} style={{ backgroundColor: '#2a3550', borderRadius: 22, padding: 16, gap: 12, width: 338 }}>
        <InboxInline s={s} />
        <View style={{ flexDirection: 'row', gap: 12, alignItems: 'center' }}>
          <InboxCircular s={s} />
          <ZeroCircular s={s} />
          <InboxRectangular s={s} now={now} />
        </View>
      </View>
    </View>
  );
}

export default function WidgetsPreview() {
  const { mode } = useSession();
  const insets = useSafeAreaInsets();
  const q = useLocalSearchParams<{ empty?: string }>();
  if (!(Platform.OS === 'web' || __DEV__ || mode?.kind === 'demo')) return null;
  const empty = q.empty === '1';
  return (
    <ScrollView style={{ flex: 1, backgroundColor: '#d9d6cf' }} contentContainerStyle={{ padding: 16, paddingTop: insets.top + 16, gap: 16, flexDirection: 'row', flexWrap: 'wrap' }}>
      <Column c={light} name="light" empty={empty} />
      <Column c={dark} name="dark" empty={empty} />
    </ScrollView>
  );
}

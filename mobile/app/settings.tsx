// Settings sheet (a transparent modal route over the screen that opened it): server + device, theme,
// notifications (placeholder until WP-N), after-send, "Disconnect this phone".
import { useState } from 'react';
import { View } from 'react-native';
import { router } from 'expo-router';
import { useSession } from '../src/data/session';
import { gutter, useTheme, type ThemePref } from '../src/theme';
import { unregisterPush } from '../src/native/push';
import { Button } from '../src/ui/Button';
import { Hairline } from '../src/ui/Hairline';
import { Sheet, SheetItem } from '../src/ui/Sheet';
import { T } from '../src/ui/T';

const THEMES: { key: ThemePref; label: string }[] = [
  { key: 'system', label: 'Match the phone' }, { key: 'light', label: 'Paper' }, { key: 'dark', label: 'Ink' },
];

function Label({ text }: { text: string }) {
  return <T v="eyebrow" c="mut" style={{ paddingHorizontal: gutter, paddingTop: 14, paddingBottom: 4 }}>{text}</T>;
}

export default function Settings() {
  const { pref, setPref } = useTheme();
  const session = useSession();
  const [open, setOpen] = useState(true);
  const close = (then?: () => void) => {
    setOpen(false);
    setTimeout(() => { if (then) then(); else if (router.canGoBack()) router.back(); else router.replace('/today'); }, 200);
  };
  const demo = session.mode?.kind === 'demo';
  const server = session.mode?.kind === 'server' ? session.mode.base.replace(/^https?:\/\//, '') : '';

  return (
    <Sheet visible={open} onClose={() => close()} title="Settings">
      <View style={{ paddingHorizontal: gutter, paddingBottom: 8, gap: 2 }}>
        <T v="row1" weight="medium">{demo ? 'Demo mail' : session.meta?.name || server}</T>
        <T v="meta" c="mut">{demo ? 'Sample data on this phone. Actions reset on restart.' : `${server} · this phone`}</T>
      </View>
      <Hairline inset={gutter} right={gutter} />
      <Label text="Look" />
      {THEMES.map((th) => <SheetItem key={th.key} label={th.label} selected={pref === th.key} onPress={() => setPref(th.key)} />)}
      <Label text="Notifications" />
      <SheetItem label="New mail that needs you" value="Off" sub="Comes with the next version" />
      <Label text="After sending" />
      <SheetItem label="As on the web" sub="Set on the web under Settings" />
      <View style={{ paddingHorizontal: gutter, paddingTop: 18, paddingBottom: 6 }}>
        <Button kind="danger" wide label={demo ? 'Leave the demo' : 'Disconnect this phone'}
          onPress={() => close(async () => { await unregisterPush().catch(() => {}); await session.disconnect(); router.replace('/pair'); })} />
      </View>
    </Sheet>
  );
}

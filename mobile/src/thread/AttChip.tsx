// One attachment chip: name, kind, size. Tap: the in-app viewer (app/attachment.tsx: images, PDF,
// text / Markdown; other files get Share / Download there). Long-press on native: download into the
// cache (Bearer header on a real server), then the share sheet (QuickLook preview on iOS).
import { useState } from 'react';
import { Platform, Pressable, View } from 'react-native';
import { router } from 'expo-router';
import { Directory, File, Paths } from 'expo-file-system';
import * as Sharing from 'expo-sharing';
import type { Att } from '../api/types';
import { useApi, useMode } from '../api/client';
import { haptics } from '../actions/haptics';
import { showPill } from '../actions/pill';
import { ERROR_MS } from '../actions/pill-core.ts';
import { useTheme } from '../theme';
import { Icon } from '../ui/Icon';
import { T } from '../ui/T';
import { attLabel, kindOf, safeName, sizeText } from './att-core.ts';

export function AttChip({ msgId, a }: { msgId: string; a: Att }) {
  const { c } = useTheme();
  const api = useApi();
  const mode = useMode();
  const [busy, setBusy] = useState(false);

  const view = () => router.push({ pathname: '/attachment',
    params: { msg: msgId, n: String(a.n), name: a.name, type: a.type, size: a.size ? String(a.size) : '' } } as never);
  const open = async () => {
    if (busy) return;
    const url = api.attachmentUrl(msgId, a.n);
    if (Platform.OS === 'web') return view();
    haptics.armed();
    setBusy(true);
    try {
      const dir = new Directory(Paths.cache, 'att');
      dir.create({ intermediates: true, idempotent: true });
      const dest = new File(dir, safeName(a.name));
      const headers = mode?.kind === 'server' ? { Authorization: `Bearer ${mode.token}` } : undefined;
      const file = await File.downloadFileAsync(url, dest, { headers, idempotent: true });
      const hasExt = /\.[a-z0-9]+$/i.test(safeName(a.name));
      await Sharing.shareAsync(file.uri, hasExt ? undefined : { mimeType: a.type });
    } catch {
      haptics.warning();
      showPill({ kind: 'error', text: 'Could not open the file', ms: ERROR_MS });
    } finally {
      setBusy(false);
    }
  };

  const size = sizeText(a.size);
  return (
    <Pressable onPress={view} onLongPress={open} accessibilityRole="button" accessibilityLabel={attLabel(a)}
      accessibilityState={{ busy }}
      style={({ pressed }) => ({ flexDirection: 'row', alignItems: 'center', gap: 8, minHeight: 44, borderRadius: 999, borderWidth: 1,
        borderColor: c.line, paddingHorizontal: 14, paddingVertical: 8, maxWidth: '100%', backgroundColor: pressed ? c.pane : 'transparent' })}>
      <Icon name="clip" color={c.mut} size={12} />
      <View style={{ flexShrink: 1 }}>
        <T v="small" weight="medium" c="accText" numberOfLines={1}>{a.name}</T>
        <T v="small" c="mut" numberOfLines={1}>{busy ? 'Downloading…' : [kindOf(a.type, a.name), size].filter(Boolean).join(' · ')}</T>
      </View>
    </Pressable>
  );
}

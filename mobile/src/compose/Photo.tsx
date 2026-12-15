// Photo button: pick from the library, upload, show chips (name, size, remove).
import { useState } from 'react';
import { Pressable, StyleSheet, Text, View } from 'react-native';
import * as ImagePicker from 'expo-image-picker';
import { useApi } from '../api/client';
import type { Upload } from '../api/types';
import { usePalette } from '../actions/palette';
import { showPill } from '../actions/pill';
import { font, space } from '../theme/tokens';

const kb = (n: number) => (n >= 1048576 ? `${(n / 1048576).toFixed(1)} MB` : `${Math.max(1, Math.round(n / 1024))} KB`);

interface Props {
  files: Upload[]; onChange: (f: Upload[]) => void;
  /** Upload in flight: `'start'`, then `true` (in the form) or `false` (failed); Send waits for it. */
  onUpload?: (phase: 'start' | boolean) => void;
}

export function Photo({ files, onChange, onUpload }: Props) {
  const p = usePalette();
  const api = useApi();
  const [busy, setBusy] = useState(false);

  const pick = async () => {
    if (busy) return;
    setBusy(true);
    let started = false;
    try {
      const r = await ImagePicker.launchImageLibraryAsync({ mediaTypes: ['images'], quality: 0.8 });
      if (r.canceled || !r.assets[0]) return;
      const a = r.assets[0];
      onUpload?.('start'); started = true;
      const blob = await (await fetch(a.uri)).blob();
      const name = a.fileName ?? `photo-${Date.now()}.jpg`;
      const up = await api.upload(name, a.mimeType ?? (blob.type || 'image/jpeg'), blob);
      onChange([...files, up]);
      started = false; onUpload?.(true);
    } catch (e) {
      if (started) onUpload?.(false);
      showPill({ kind: 'error', text: `Photo not added · ${e instanceof Error ? e.message : 'failed'}` });
    } finally { setBusy(false); }
  };

  return (
    <View style={st.wrap}>
      {files.map((f) => (
        <Pressable key={f.id} accessibilityLabel={`Remove ${f.name}`} onPress={() => onChange(files.filter((x) => x.id !== f.id))}
          style={[st.chip, { backgroundColor: p.accSub }]}>
          <Text style={[st.t, { color: p.accText }]} numberOfLines={1}>{f.size > 0 ? `${f.name} · ${kb(f.size)}` : f.name}  ×</Text>
        </Pressable>
      ))}
      <Pressable accessibilityRole="button" accessibilityLabel="Add photo" onPress={pick} disabled={busy}
        style={[st.btn, { borderColor: p.line2, opacity: busy ? 0.5 : 1 }]}>
        <Text style={[st.t, { color: p.fg2 }]}>{busy ? 'Adding…' : 'Photo'}</Text>
      </Pressable>
    </View>
  );
}

const st = StyleSheet.create({
  wrap: { flexDirection: 'row', flexWrap: 'wrap', gap: space.s, alignItems: 'center', paddingHorizontal: space.l, paddingVertical: space.m },
  chip: { paddingHorizontal: 12, paddingVertical: 8, borderRadius: 999, maxWidth: '100%' },
  btn: { paddingHorizontal: 14, minHeight: 44, justifyContent: 'center', borderRadius: 999, borderWidth: 1 },
  t: { fontFamily: font.sansMedium, fontSize: 14 },
});

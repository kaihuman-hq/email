// Signature editor for one sending address.
import { useEffect, useState } from 'react';
import { ScrollView, Switch, TextInput, View } from 'react-native';
import { useLocalSearchParams } from 'expo-router';
import { useApi } from '../src/api/client';
import { haptics } from '../src/actions/haptics';
import { invalidate, useSignatures } from '../src/data/queries';
import { goBack } from '../src/nav/back';
import { gutter, useTheme } from '../src/theme';
import { Bar } from '../src/ui/Bar';
import { ScreenTitle } from '../src/ui/ScreenTitle';
import { Button } from '../src/ui/Button';
import { T } from '../src/ui/T';

function Row({ label, v, set }: { label: string; v: boolean; set: (b: boolean) => void }) {
  const { c } = useTheme();
  return (
    <View style={{ flexDirection: 'row', alignItems: 'center', minHeight: 48 }}>
      <T v="row1" style={{ flex: 1 }}>{label}</T>
      <Switch value={v} onValueChange={set} accessibilityRole="switch" accessibilityLabel={label} trackColor={{ true: c.acc, false: c.line2 }} />
    </View>
  );
}

export default function SignatureScreen() {
  const { addr = '' } = useLocalSearchParams<{ addr?: string }>();
  const api = useApi();
  const { c, t } = useTheme();
  const sigs = useSignatures();
  const [md, setMd] = useState('');
  const [nm, setNm] = useState(true);
  const [rp, setRp] = useState(true);
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState('');
  const cur = sigs.data?.items.find((s) => s.addr === addr);
  useEffect(() => { if (cur) { setMd(cur.markdown); setNm(cur.new_mail); setRp(cur.replies); } }, [cur?.addr, sigs.dataUpdatedAt]); // eslint-disable-line react-hooks/exhaustive-deps

  const save = async () => {
    setBusy(true); setErr('');
    try {
      await api.signatures.put(addr, { markdown: md, new_mail: nm, replies: rp });
      invalidate('signatures');
      haptics.success();
      goBack('/settings');
    } catch { haptics.warning(); setErr('Could not save. Try again.'); setBusy(false); }
  };
  return (
    <View style={{ flex: 1, backgroundColor: c.bg }}>
      <Bar onBack={() => goBack('/settings')} />
      <ScrollView keyboardShouldPersistTaps="handled" contentContainerStyle={{ paddingHorizontal: gutter, paddingBottom: 40, gap: 12 }}>
        <View style={{ marginHorizontal: -gutter, marginBottom: -12 }}><ScreenTitle title="Signature" /></View>
        <T v="meta" c="mut">{addr}</T>
        <TextInput value={md} onChangeText={setMd} multiline placeholder="Your signature (markdown)" placeholderTextColor={c.mut}
          accessibilityLabel="Signature text" autoCapitalize="sentences"
          style={[t.row1, { minHeight: 160, textAlignVertical: 'top', borderRadius: 12, borderWidth: 1, borderColor: c.line2, padding: 12, color: c.fg }]} />
        <Row label="New mail" v={nm} set={setNm} />
        <Row label="Replies" v={rp} set={setRp} />
        {err ? <T v="small" c="bad" accessibilityRole="alert">{err}</T> : null}
        <Button kind="accent" wide label={busy ? 'Saving…' : 'Save'} disabled={busy} onPress={() => void save()} />
      </ScrollView>
    </View>
  );
}

// QR scanner for pairing (expo-camera). Native only; on web the manual form is used. A scanned link
// (or legacy `<base>#<code>`) goes to /connect, which checks /meta and asks before pairing.
import { useRef } from 'react';
import { Platform, Pressable, StyleSheet, Text, View } from 'react-native';
import { router } from 'expo-router';
import { connectHref, parsePair } from './pair-core';

export const canScan = Platform.OS !== 'web';

type Props = { onCancel: () => void };

export function PairScan(props: Props) {
  return canScan ? <Scanner {...props} /> : null;
}

function Scanner({ onCancel }: Props) {
  const C = require('expo-camera') as typeof import('expo-camera');
  const [perm, ask] = C.useCameraPermissions();
  const done = useRef(false);
  if (!perm) return <View style={s.fill} />;
  if (!perm.granted) {
    return (
      <View style={[s.fill, s.center]}>
        <Text style={s.text}>Camera access is needed to scan the code on /security.</Text>
        <Pressable accessibilityRole="button" onPress={ask} style={s.btn}><Text style={s.btnText}>Allow camera</Text></Pressable>
        <Pressable accessibilityRole="button" onPress={onCancel} style={s.btn}><Text style={s.btnText}>Type it instead</Text></Pressable>
      </View>
    );
  }
  return (
    <View style={s.fill}>
      <C.CameraView
        style={s.fill}
        facing="back"
        barcodeScannerSettings={{ barcodeTypes: ['qr'] }}
        onBarcodeScanned={(e) => {
          if (done.current) return;
          const p = parsePair(e.data);
          if (p) { done.current = true; router.replace(connectHref(p) as never); }
        }}
      />
      <Pressable accessibilityRole="button" onPress={onCancel} style={[s.btn, s.float]}><Text style={s.btnText}>Cancel</Text></Pressable>
    </View>
  );
}

const s = StyleSheet.create({
  fill: { flex: 1 },
  center: { alignItems: 'center', justifyContent: 'center', padding: 24, gap: 12 },
  text: { textAlign: 'center' },
  btn: { paddingVertical: 12, paddingHorizontal: 20, borderRadius: 12, backgroundColor: '#222' },
  btnText: { color: '#fff', fontSize: 16 },
  float: { position: 'absolute', bottom: 40, alignSelf: 'center' },
});

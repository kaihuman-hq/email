// QR scanner for pairing (expo-camera). Native only; on web the manual form is used.
import { Platform, Pressable, StyleSheet, Text, View } from 'react-native';
import { parseQr, type PairInput } from './pair-core';

export const canScan = Platform.OS !== 'web';

export function PairScan({ onScan, onCancel }: { onScan: (p: PairInput) => void; onCancel: () => void }) {
  if (!canScan) return null;
  const C = require('expo-camera') as typeof import('expo-camera');
  const [perm, ask] = C.useCameraPermissions();
  let done = false;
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
          if (done) return;
          const p = parseQr(e.data);
          if (p) { done = true; onScan(p); }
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

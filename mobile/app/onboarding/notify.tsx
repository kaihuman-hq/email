import { useState } from 'react';
import { Pressable, Switch, Text, View } from 'react-native';
import { router } from 'expo-router';
import { registerPush } from '../../src/native/push';

// Onboarding step: notifications. Permission is asked on the button, not at launch.
export default function NotifyStep() {
  const [hide, setHide] = useState(false);
  const [msg, setMsg] = useState('');
  const next = () => router.replace('/onboarding/lock');
  const turnOn = async () => {
    try {
      if (await registerPush({ hideContent: hide })) next();
      else setMsg('Notifications are off. You can turn them on in iOS Settings.');
    } catch (e) {
      setMsg(`Could not register: ${e instanceof Error ? e.message : 'error'}`);
    }
  };
  return (
    <View style={{ flex: 1, padding: 24, justifyContent: 'center', gap: 16 }}>
      <Text accessibilityRole="header" style={{ fontSize: 26, fontWeight: '600' }}>Know when mail needs you</Text>
      <Text>Alerts for new mail in Needs answer and the Screener. The badge counts what is waiting.</Text>
      <View style={{ flexDirection: 'row', alignItems: 'center', justifyContent: 'space-between' }}>
        <Text>Hide content (show “New mail” only)</Text>
        <Switch value={hide} onValueChange={setHide} />
      </View>
      {msg ? <Text accessibilityRole="alert">{msg}</Text> : null}
      <Pressable accessibilityRole="button" onPress={turnOn}><Text style={{ fontSize: 17, fontWeight: '600' }}>Turn on notifications</Text></Pressable>
      <Pressable accessibilityRole="button" onPress={next}><Text>Not now</Text></Pressable>
    </View>
  );
}

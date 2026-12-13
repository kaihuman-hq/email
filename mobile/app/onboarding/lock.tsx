import { useState } from 'react';
import { Pressable, Text, View } from 'react-native';
import { router } from 'expo-router';
import { authenticate, lockAvailable, saveLockPref } from '../../src/native/lock';

// Onboarding step: Face ID lock.
export default function LockStep() {
  const [msg, setMsg] = useState('');
  const done = () => router.replace('/today');
  const turnOn = async () => {
    if (!(await lockAvailable())) { setMsg('Face ID or a passcode is not set up on this phone.'); return; }
    if (!(await authenticate())) { setMsg('Not confirmed. The lock stays off.'); return; }
    await saveLockPref(true);
    done();
  };
  return (
    <View style={{ flex: 1, padding: 24, justifyContent: 'center', gap: 16 }}>
      <Text accessibilityRole="header" style={{ fontSize: 26, fontWeight: '600' }}>Lock with Face ID</Text>
      <Text>Ask for Face ID when you open the app or come back after 30 seconds away.</Text>
      {msg ? <Text accessibilityRole="alert">{msg}</Text> : null}
      <Pressable accessibilityRole="button" onPress={turnOn}><Text style={{ fontSize: 17, fontWeight: '600' }}>Turn on Face ID</Text></Pressable>
      <Pressable accessibilityRole="button" onPress={done}><Text>Not now</Text></Pressable>
    </View>
  );
}

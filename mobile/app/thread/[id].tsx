import { useLocalSearchParams } from 'expo-router';
import { Text, View } from 'react-native';

// Stub (WP-M1 step 0).
export default function ThreadScreen() {
  const { id } = useLocalSearchParams<{ id: string }>();
  return <View style={{ flex: 1, alignItems: 'center', justifyContent: 'center' }}><Text>Thread {id}</Text></View>;
}

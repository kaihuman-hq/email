import { Redirect } from 'expo-router';
import { useSession } from '../src/data/session';

export default function Index() {
  const { mode } = useSession();
  return <Redirect href={mode ? '/today' : '/pair'} />;
}

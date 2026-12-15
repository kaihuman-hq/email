// The one QueryClient plus the AsyncStorage persister (shared by queries.tsx and session.tsx).
import { QueryClient } from '@tanstack/react-query';
import AsyncStorage from '@react-native-async-storage/async-storage';
import type { PersistedClient, Persister } from '@tanstack/react-query-persist-client';

export const MAX_AGE = 7 * 24 * 60 * 60 * 1000;

export const queryClient = new QueryClient({
  defaultOptions: { queries: { gcTime: MAX_AGE, staleTime: 15_000, retry: 1 } },
});

export function persisterFor(key: string): Persister {
  return {
    persistClient: async (c: PersistedClient) => { await AsyncStorage.setItem(key, JSON.stringify(c)); },
    restoreClient: async () => {
      const raw = await AsyncStorage.getItem(key);
      if (!raw) return undefined;
      try { return JSON.parse(raw) as PersistedClient; } catch { return undefined; }
    },
    removeClient: async () => { await AsyncStorage.removeItem(key); },
  };
}

export async function clearCache(key?: string) {
  queryClient.clear();
  if (key) await AsyncStorage.removeItem(key);
}

// The app's one Api instance: http (paired server) or fixture (demo). Screens use useApi().
import { createContext, useContext } from 'react';
import type { Api } from './types';

export type Mode = { kind: 'demo' } | { kind: 'server'; base: string; token: string };

export const ApiContext = createContext<{ api: Api | null; mode: Mode | null }>({ api: null, mode: null });

export function useApi(): Api {
  const { api } = useContext(ApiContext);
  if (!api) throw new Error('useApi outside a paired session');
  return api;
}

export function useMode(): Mode | null {
  return useContext(ApiContext).mode;
}

// SessionProvider: stored mode (demo / paired server), token storage, the one Api instance.
import { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import { Platform } from 'react-native';
import AsyncStorage from '@react-native-async-storage/async-storage';
import { router } from 'expo-router';
import { ApiContext, type Mode } from '../api/client';
import { fixtureApi } from '../api/fixture';
import { httpApi } from '../api/http';
import type { Api, Meta } from '../api/types';
import { clearCache } from './cache';
import { normalizeBase } from './base-core';

// Module-level handle on the active Api, for code outside React (runOps, background refresh).
let active: Api | null = null;
export function setCurrentApi(api: Api | null) { active = api; }
export function currentApi(): Api {
  if (!active) throw new Error('no active session');
  return active;
}

const MODE_KEY = 'kmail.mode';
const TOKEN_KEY = 'kmail.token';

export function cacheKey(mode: Mode | null): string {
  return `kmail.cache.${mode ? (mode.kind === 'demo' ? 'demo' : mode.base) : 'none'}`;
}

// Token: Keychain / Keystore on native, AsyncStorage on web. Native modules load lazily.
const secret = {
  async get(): Promise<string | null> {
    if (Platform.OS === 'web') return AsyncStorage.getItem(TOKEN_KEY);
    const S = await import('expo-secure-store');
    return S.getItemAsync(TOKEN_KEY);
  },
  async set(v: string): Promise<void> {
    if (Platform.OS === 'web') return AsyncStorage.setItem(TOKEN_KEY, v);
    const S = await import('expo-secure-store');
    await S.setItemAsync(TOKEN_KEY, v);
  },
  async del(): Promise<void> {
    if (Platform.OS === 'web') return AsyncStorage.removeItem(TOKEN_KEY);
    const S = await import('expo-secure-store');
    await S.deleteItemAsync(TOKEN_KEY);
  },
};

export interface Session {
  ready: boolean;
  mode: Mode | null;
  meta: Meta | null;
  /** Web under /m/: the page's own origin, else undefined. */
  defaultBase: string | undefined;
  connectDemo(): Promise<void>;
  checkServer(base: string): Promise<Meta>;
  connectServer(base: string, code: string): Promise<void>;
  disconnect(): Promise<void>;
}

const SessionContext = createContext<Session | null>(null);

export function useSession(): Session {
  const s = useContext(SessionContext);
  if (!s) throw new Error('useSession outside SessionProvider');
  return s;
}

function webDefaults(): { demo: boolean; server: string | undefined; base: string | undefined } {
  if (Platform.OS !== 'web' || typeof window === 'undefined') return { demo: false, server: undefined, base: undefined };
  const q = new URLSearchParams(window.location.search);
  const under = window.location.pathname.startsWith('/m/') || window.location.pathname === '/m';
  const base = under ? window.location.origin : undefined;
  return { demo: q.get('demo') === '1', server: q.has('server') ? q.get('server') || base || window.location.origin : undefined, base };
}

export function SessionProvider({ children }: { children: ReactNode }) {
  const [mode, setMode] = useState<Mode | null>(null);
  const [ready, setReady] = useState(false);
  const [meta, setMeta] = useState<Meta | null>(null);
  const modeRef = useRef<Mode | null>(null);
  modeRef.current = mode;
  const defaults = useMemo(webDefaults, []);

  const persist = useCallback(async (m: Mode) => {
    await AsyncStorage.setItem(MODE_KEY, JSON.stringify(m.kind === 'demo' ? { kind: 'demo' } : { kind: 'server', base: m.base }));
    if (m.kind === 'server') await secret.set(m.token);
  }, []);

  const disconnect = useCallback(async () => {
    const m = modeRef.current;
    if (m?.kind === 'server') {
      try { await httpApi({ base: m.base, token: m.token }).device.del(); } catch { /* offline or already revoked */ }
    }
    await clearCache(cacheKey(m));
    await AsyncStorage.removeItem(MODE_KEY);
    await secret.del().catch(() => {});
    setCurrentApi(null);
    setMeta(null);
    setMode(null);
  }, []);

  const unauthorized = useRef(false);
  const onUnauthorized = useCallback(() => {
    if (unauthorized.current) return;
    unauthorized.current = true;
    disconnect().finally(() => { unauthorized.current = false; router.replace('/pair'); });
  }, [disconnect]);

  const api: Api | null = useMemo(() => {
    const a = !mode ? null : mode.kind === 'demo' ? fixtureApi() : httpApi({ base: mode.base, token: mode.token, onUnauthorized });
    setCurrentApi(a);
    return a;
  }, [mode, onUnauthorized]);

  const connectDemo = useCallback(async () => {
    const m: Mode = { kind: 'demo' };
    await persist(m);
    setMode(m);
  }, [persist]);

  const checkServer = useCallback(async (base: string): Promise<Meta> => {
    const b = normalizeBase(base, defaults.base);
    const m = await httpApi({ base: b }).meta();
    if (m.api !== 1) throw new Error('This server speaks another API version');
    setMeta(m);
    return m;
  }, []);

  const connectServer = useCallback(async (base: string, code: string) => {
    const b = normalizeBase(base, defaults.base);
    const out = await httpApi({ base: b }).pair(code.trim(), `kmail ${Platform.OS}`);
    const m: Mode = { kind: 'server', base: b, token: out.token };
    await persist(m);
    setMode(m);
  }, [persist]);

  useEffect(() => {
    let live = true;
    (async () => {
      try {
        if (defaults.demo) { await connectDemo(); return; }
        if (defaults.server) {
          const found = await checkServer(defaults.server);
          if (found.demo) { await connectServer(defaults.server, 'mock'); return; }
        }
        const raw = await AsyncStorage.getItem(MODE_KEY);
        if (!raw || !live) return;
        const stored = JSON.parse(raw) as { kind: string; base?: string };
        if (stored.kind === 'demo') setMode({ kind: 'demo' });
        else if (stored.kind === 'server' && stored.base) {
          const token = await secret.get();
          if (token) setMode({ kind: 'server', base: stored.base, token });
        }
      } catch { /* start unpaired */ } finally {
        if (live) setReady(true);
      }
    })();
    return () => { live = false; };
  }, [defaults, connectDemo, checkServer, connectServer]);

  const session = useMemo<Session>(() => ({
    ready, mode, meta, defaultBase: defaults.base, connectDemo, checkServer, connectServer, disconnect,
  }), [ready, mode, meta, defaults, connectDemo, checkServer, connectServer, disconnect]);

  const value = useMemo(() => ({ api, mode }), [api, mode]);
  return (
    <SessionContext.Provider value={session}>
      <ApiContext.Provider value={value}>{children}</ApiContext.Provider>
    </SessionContext.Provider>
  );
}

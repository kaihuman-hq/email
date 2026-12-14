// Query hooks over the active Api, one persisted cache (7 days, per mode).
import { useEffect, useMemo, type ReactNode } from 'react';
import { useInfiniteQuery, useQuery } from '@tanstack/react-query';
import { PersistQueryClientProvider } from '@tanstack/react-query-persist-client';
import '../api/fixture-manage-data';
import type { ActionsOut, ActivityRange, AgendaItem2, Config, Home, ListPage, SenderRule, View, View2 } from '../api/types';
import { fromHome } from '../calendar/agenda-core';
import { badge } from '../outbox/outbox-core';
import { setFailedSends } from '../nav/more-core';
import { useApi, useMode } from '../api/client';
import { MAX_AGE, persisterFor, queryClient } from './cache';
import { cacheKey } from './session';
import { onActions } from '../actions/run';

const tzo = () => new Date().getTimezoneOffset();

export function DataProvider({ children }: { children: ReactNode }) {
  const mode = useMode();
  const key = cacheKey(mode);
  const persister = useMemo(() => persisterFor(key), [key]);
  return (
    <PersistQueryClientProvider key={key} client={queryClient} persistOptions={{ persister, maxAge: MAX_AGE, buster: 'v1' }}>
      {children}
    </PersistQueryClientProvider>
  );
}

export function useHome() {
  const api = useApi();
  return useQuery({ queryKey: ['home'], queryFn: () => api.home(tzo()) });
}

export function useList(view: View, stack?: string) {
  const api = useApi();
  return useInfiniteQuery({
    queryKey: ['list', view, stack ?? null],
    initialPageParam: undefined as { after: string; asof: string } | undefined,
    queryFn: ({ pageParam }): Promise<ListPage> => api.list(view, { after: pageParam?.after, asof: pageParam?.asof, stack }),
    getNextPageParam: (p: ListPage) => (p.next ? { after: p.next, asof: p.asof } : undefined),
  });
}

export function useThread(id: string) {
  const api = useApi();
  return useQuery({ queryKey: ['thread', id], queryFn: () => api.thread(id) });
}

export function useScreener() {
  const api = useApi();
  return useQuery({ queryKey: ['screener'], queryFn: () => api.screener() });
}

export function useIdentities() {
  const api = useApi();
  return useQuery({ queryKey: ['identities'], queryFn: () => api.identities(), staleTime: 10 * 60_000 });
}

export function useMeta() {
  const api = useApi();
  return useQuery({ queryKey: ['meta'], queryFn: () => api.meta(), staleTime: 10 * 60_000 });
}

/** After 1 s on screen an unread thread is marked read. */
export function useMarkRead(id: string | undefined, unread: boolean): void {
  const api = useApi();
  useEffect(() => {
    if (!id || !unread) return;
    const t = setTimeout(() => {
      // Bypasses runOps on purpose: marking read is silent (no undo pill, no haptics).
      api.actions([{ op: 'read', ids: [id] }]).then((out) => {
        refreshAfterActions(out);
        queryClient.invalidateQueries({ queryKey: ['thread', id] });
      }).catch(() => {});
    }, 1000);
    return () => clearTimeout(t);
  }, [api, id, unread]);
}

/** Live events: any event refetches home and lists; `resync` also threads. */
export function useLive(): void {
  const api = useApi();
  useEffect(() => {
    let timer: ReturnType<typeof setTimeout> | undefined;
    let resync = false;
    const stop = api.events((e) => {
      if (e.type === 'resync') resync = true;
      if (timer) return;
      timer = setTimeout(() => {
        timer = undefined;
        queryClient.invalidateQueries({ queryKey: ['home'] });
        queryClient.invalidateQueries({ queryKey: ['list'] });
        queryClient.invalidateQueries({ queryKey: ['screener'] });
        if (resync) queryClient.invalidateQueries({ queryKey: ['thread'] });
        resync = false;
      }, 300);
    });
    // Undo / failure restores from runOps: the rows come back through a refetch.
    const offActions = onActions((e) => {
      if (e.type === 'changed' && e.out) refreshAfterActions(e.out);
      else if (e.type !== 'hide') {
        queryClient.invalidateQueries({ queryKey: ['list'] });
        queryClient.invalidateQueries({ queryKey: ['home'] });
        queryClient.invalidateQueries({ queryKey: ['screener'] });
      }
    });
    return () => { stop(); offActions(); if (timer) clearTimeout(timer); };
  }, [api]);
}

/** Write the server's fresh numbers into the cached Home, then refetch the lists. */
export function refreshAfterActions(out: ActionsOut): void {
  queryClient.setQueryData<Home>(['home'], (h) => (h ? { ...h, counts: out.counts, open: out.open, needs_you: out.needs_you } : h));
  queryClient.invalidateQueries({ queryKey: ['list'] });
  queryClient.invalidateQueries({ queryKey: ['home'] });
  queryClient.invalidateQueries({ queryKey: ['screener'] });
}

/** Invalidate the query caches under these first keys, e.g. `invalidate('outbox', 'list')`. */
export function invalidate(...keys: string[]): void {
  for (const k of keys) queryClient.invalidateQueries({ queryKey: [k] });
}

export function useActivity(range: ActivityRange) {
  const api = useApi();
  return useQuery({ queryKey: ['activity', range], queryFn: () => api.activity(tzo(), range) });
}

export function useProjects() {
  const api = useApi();
  return useQuery({ queryKey: ['projects'], queryFn: () => api.projects.list() });
}

export function useProjectContacts(p: string) {
  const api = useApi();
  return useQuery({ queryKey: ['project-contacts', p], queryFn: () => api.projects.contacts(p) });
}

export function useRules() {
  const api = useApi();
  return useQuery({ queryKey: ['rules'], queryFn: () => api.rules.list() });
}

export function useSenderRules(q = '') {
  const api = useApi();
  return useInfiniteQuery({
    queryKey: ['sender-rules', q],
    initialPageParam: undefined as string | undefined,
    queryFn: ({ pageParam }): Promise<{ items: SenderRule[]; next: string | null }> => api.senderRules(q || undefined, pageParam),
    getNextPageParam: (p: { next: string | null }) => p.next ?? undefined,
  });
}

export function useOutbox() {
  const api = useApi();
  const q = useQuery({ queryKey: ['outbox'], queryFn: () => api.outbox.get() });
  useEffect(() => { if (q.data) setFailedSends(badge(q.data)); }, [q.data]);
  return q;
}

export function useSignatures() {
  const api = useApi();
  return useQuery({ queryKey: ['signatures'], queryFn: () => api.signatures.list() });
}

export function usePrefs() {
  const api = useApi();
  return useQuery({ queryKey: ['prefs'], queryFn: () => api.prefsGet() });
}

/** Any v2 view: label (`l`) and project (`p`) views take their name. */
export function useList2(view: View2, q: { l?: string; p?: string } = {}) {
  const api = useApi();
  return useInfiniteQuery({
    queryKey: ['list', view, q.l ?? q.p ?? null],
    initialPageParam: undefined as { after: string; asof: string } | undefined,
    queryFn: ({ pageParam }): Promise<ListPage> => api.list(view, { after: pageParam?.after, asof: pageParam?.asof, l: q.l, p: q.p }),
    getNextPageParam: (p: ListPage) => (p.next ? { after: p.next, asof: p.asof } : undefined),
  });
}

type AgendaOut = { connected: boolean; items: AgendaItem2[] };
type AgendaApi = { agenda?: (tzo: number, days: number) => Promise<AgendaOut> };

/** `api.agenda` (ApiTriage) when present; a 404 / network failure or no method falls back to the home agenda. */
export function useAgenda(days = 14) {
  const api = useApi();
  return useQuery({
    queryKey: ['agenda', days],
    queryFn: async (): Promise<AgendaOut> => {
      const fn = (api as AgendaApi).agenda;
      if (fn) {
        try {
          const out = await fn.call(api, tzo(), days);
          if (out && Array.isArray(out.items)) return out;
        } catch (e) {
          const s = (e as { status?: number }).status;
          if (s !== undefined && s !== 404 && s !== 0) throw e;
        }
      }
      return { connected: true, items: fromHome((await api.home(tzo())).agenda) };
    },
  });
}

/** `api.config` (ApiTriage, WP-M3) when present, else null. */
export function useConfig() {
  const api = useApi();
  return useQuery({
    queryKey: ['config'],
    queryFn: async (): Promise<Config | null> => {
      const fn = (api as { config?: () => Promise<Config> }).config;
      return fn ? fn.call(api) : null;
    },
    staleTime: 10 * 60_000,
  });
}

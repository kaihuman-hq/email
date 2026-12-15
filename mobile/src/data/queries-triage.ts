// Query hooks for WP-M3 (config, project names) and the thread refresh after triage actions.
import { useEffect } from 'react';
import { useQuery } from '@tanstack/react-query';
import { useApi } from '../api/client';
import type { Api, Config } from '../api/types';
import { onActions } from '../actions/run';
import { queryClient } from './cache';

/** `GET /config` (labels, kaihuman link, delete-after days, categories); 5 min fresh. */
export function useConfig() {
  const api = useApi();
  return useQuery<Config>({ queryKey: ['config'], queryFn: () => api.config(), staleTime: 5 * 60_000 });
}

type ProjectsApi = { projects?: { list?: () => Promise<{ items: { name: string; hue?: number; editable?: boolean }[] }> } };

/**
 * Project names for the picker: WP-M4's `projects.list()` when the Api has it (merge), else none;
 * the picker adds the names already on the threads and a "New project" row.
 */
export function useProjects() {
  const api = useApi() as Api & ProjectsApi;
  return useQuery({
    queryKey: ['projects', 'names'],
    queryFn: async () => (api.projects?.list ? (await api.projects.list()).items.filter((p) => p.editable !== false) : []),
    staleTime: 60_000,
  });
}

/** Thread docs show labels / projects / state: refetch them after every action (and its undo). */
export function useThreadRefresh(id: string | undefined): void {
  useEffect(() => onActions((e) => {
    if (e.type === 'changed') {
      if (id) queryClient.invalidateQueries({ queryKey: ['thread', id] });
      queryClient.invalidateQueries({ queryKey: ['config'] });
    }
  }), [id]);
}

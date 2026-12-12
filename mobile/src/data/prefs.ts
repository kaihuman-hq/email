// Tiny AsyncStorage-backed preferences.
import { useCallback, useEffect, useState } from 'react';
import AsyncStorage from '@react-native-async-storage/async-storage';
import type { View } from '../api/types';

function usePref<T extends string>(key: string, fallback: T, ok: (v: string) => v is T): [T, (v: T) => void] {
  const [value, setValue] = useState<T>(fallback);
  useEffect(() => {
    let live = true;
    AsyncStorage.getItem(key).then((v) => { if (live && v && ok(v)) setValue(v); }).catch(() => {});
    return () => { live = false; };
  }, [key]);
  const set = useCallback((v: T) => { setValue(v); AsyncStorage.setItem(key, v).catch(() => {}); }, [key]);
  return [value, set];
}

const VIEWS = ['screener', 'needs-answer', 'waiting', 'feed', 'paper-trail', 'done', 'todos', 'set-aside', 'snoozed'];
const isView = (v: string): v is View => VIEWS.includes(v);
export type ThemePref = 'system' | 'light' | 'dark';
const isTheme = (v: string): v is ThemePref => v === 'system' || v === 'light' || v === 'dark';

export function useLastView(): [View, (v: View) => void] {
  return usePref<View>('kmail.lastView', 'needs-answer', isView);
}
export function useThemePref(): [ThemePref, (v: ThemePref) => void] {
  return usePref<ThemePref>('kmail.theme', 'system', isTheme);
}

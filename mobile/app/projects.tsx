// Projects: Gmail labels under Projects/. Tap opens one; long-press (or the Rename action) renames.
import { useState } from 'react';
import { Pressable, RefreshControl, TextInput, View } from 'react-native';
import Animated from 'react-native-reanimated';
import { router } from 'expo-router';
import type { Project } from '../src/api/types-manage';
import { haptics } from '../src/actions/haptics';
import { invalidate, useProjects } from '../src/data/queries';
import { currentApi } from '../src/data/session';
import { rowTime } from '../src/time-core';
import { gutter, useTheme } from '../src/theme';
import { IconButton } from '../src/ui/Bar';
import { Dock, useDockInset } from '../src/ui/Dock';
import { StatusScrim, TopActions } from '../src/ui/TopActions';
import { ScreenTitle } from '../src/ui/ScreenTitle';
import { Button } from '../src/ui/Button';
import { Empty } from '../src/ui/Empty';
import { Sheet } from '../src/ui/Sheet';
import { T } from '../src/ui/T';
import { tzo, useNow } from '../src/ui/clock';

export const hue = (h: number, s = 52, l = 52) => `hsl(${Math.round(h) % 360}, ${s}%, ${l}%)`;
const plural = (n: number, w: string) => `${n} ${w}${n === 1 ? '' : 's'}`;

function NameSheet({ title, initial, action, visible, onClose, onSubmit }: {
  title: string; initial: string; action: string; visible: boolean; onClose: () => void;
  onSubmit: (name: string) => Promise<string | null>;
}) {
  const { c } = useTheme();
  const [name, setName] = useState(initial);
  const [err, setErr] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const go = async () => {
    const v = name.trim();
    if (!v || busy) return;
    setBusy(true);
    const e = await onSubmit(v);
    setBusy(false);
    if (e) setErr(e); else { setErr(null); onClose(); }
  };
  return (
    <Sheet visible={visible} onClose={onClose} title={title}>
      <View style={{ paddingHorizontal: gutter, paddingBottom: 12, gap: 12 }}>
        <TextInput value={name} onChangeText={(t) => { setName(t); setErr(null); }} autoFocus autoCapitalize="sentences"
          accessibilityLabel="Project name" placeholder="Project name" placeholderTextColor={c.mut} returnKeyType="done" onSubmitEditing={go}
          style={{ minHeight: 48, borderRadius: 14, borderWidth: 1, borderColor: err ? c.bad : c.line2, paddingHorizontal: 14, color: c.fg, fontSize: 17, backgroundColor: c.card }} />
        {err ? <T v="meta" c="bad" accessibilityRole="alert">{err}</T> : null}
        <Button label={action} kind="accent" wide disabled={!name.trim() || busy} onPress={go} />
      </View>
    </Sheet>
  );
}

export default function Projects() {
  const { c } = useTheme();
  const q = useProjects();
  const now = useNow();
  const [creating, setCreating] = useState(false);
  const [renaming, setRenaming] = useState<Project | null>(null);
  const items = q.data?.items ?? [];

  const fail = (e: unknown) => ((e as { code?: string; status?: number }).code === 'conflict' || (e as { status?: number }).status === 409
    ? 'A project with that name exists' : "Couldn't save. Try again.");
  const create = async (name: string) => {
    try { await currentApi().projects.create(name); invalidate('projects'); haptics.commit(); return null; } catch (e) { haptics.warning(); return fail(e); }
  };
  const rename = async (to: string) => {
    if (!renaming) return null;
    try { await currentApi().projects.rename(renaming.name, to); invalidate('projects', 'list'); haptics.commit(); return null; } catch (e) { haptics.warning(); return fail(e); }
  };
  const inset = useDockInset();
  const open = (p: Project) => router.push({ pathname: '/project', params: { p: p.name } } as never);

  return (
    <View style={{ flex: 1, backgroundColor: c.bg }}>
      <Animated.FlatList
        data={items}
        ListHeaderComponent={<><TopActions right={<IconButton icon="plus" label="New project" onPress={() => setCreating(true)} />} />
          <ScreenTitle title="Projects" /></>}
        keyExtractor={(p) => p.name}
        refreshControl={<RefreshControl refreshing={q.isRefetching} onRefresh={() => { void q.refetch(); }} tintColor={c.mut} />}
        ListEmptyComponent={q.isPending ? undefined : q.isError
          ? <Empty title="Projects are out of reach." lines={['Pull to try again.']} action="Try again" onAction={() => q.refetch()} />
          : <Empty title="No projects yet." lines={['A project groups mail around one piece of work.']} action="New project" onAction={() => setCreating(true)} />}
        contentContainerStyle={{ paddingBottom: inset }}
        renderItem={({ item: p }) => (
          <Pressable onPress={() => open(p)} onLongPress={p.editable ? () => setRenaming(p) : undefined}
            accessibilityRole="button"
            accessibilityLabel={`${p.name}. ${plural(p.threads, 'conversation')}, ${p.unread_threads} unread`}
            accessibilityActions={p.editable ? [{ name: 'rename', label: 'Rename' }] : undefined}
            onAccessibilityAction={(e) => { if (e.nativeEvent.actionName === 'rename') setRenaming(p); }}
            style={({ pressed }) => ({ minHeight: 64, flexDirection: 'row', alignItems: 'center', gap: 14, paddingHorizontal: gutter,
              paddingVertical: 12, backgroundColor: pressed ? c.paper2 : 'transparent' })}>
            <View style={{ width: 12, height: 12, borderRadius: 6, backgroundColor: hue(p.hue) }} />
            <View style={{ flex: 1, gap: 2 }}>
              <T v="row1" numberOfLines={1}>{p.name}</T>
              <T v="meta" c="mut" numberOfLines={1}>{`${plural(p.threads, 'conversation')} · ${p.unread_threads} unread`}</T>
            </View>
            {p.last_at ? <T v="time" c="mut">{rowTime(p.last_at, now, tzo())}</T> : null}
          </Pressable>
        )}
      />
      <StatusScrim />
      <Dock active="projects" />
      {creating ? <NameSheet title="New project" initial="" action="Create" visible onClose={() => setCreating(false)} onSubmit={create} /> : null}
      {renaming ? <NameSheet title="Rename project" initial={renaming.name} action="Rename" visible onClose={() => setRenaming(null)} onSubmit={rename} /> : null}
    </View>
  );
}

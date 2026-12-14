// Thread actions sheet: four big buttons on top (Done, Later, Move, To do), then the list from
// actions-core (state in the labels, destructive rows last). Spam / Delete / Unsubscribe need a
// second tap: the row turns into "Tap again to …" with a warning haptic.
import { useEffect, useState } from 'react';
import { Pressable, ScrollView, StyleSheet, Text, View, useWindowDimensions } from 'react-native';
import type { Config, Thread, View2 } from '../api/types';
import { usePalette } from '../actions/palette';
import { haptics } from '../actions/haptics';
import { font } from '../theme/tokens';
import { Icon, type IconName } from '../ui/Icon';
import { ActionRow } from './ActionRow';
import { BottomSheet } from './BottomSheet';
import { confirmText, listActions, topActions, type ActKey } from './actions-core.ts';

const ICON: Record<string, IconName> = { check: 'check', clock: 'clock', move: 'chevron', todo: 'plus' };

export interface ThreadActionsProps {
  open: boolean;
  onClose: () => void;
  doc: { thread: Thread; unsub?: boolean };
  cfg: Partial<Pick<Config, 'kaihuman_url'>>;
  view: View2;
  onPick: (key: ActKey) => void;
}

export function ThreadActions({ open, onClose, doc, cfg, view, onPick }: ThreadActionsProps) {
  const pal = usePalette();
  const { height } = useWindowDimensions();
  const [armed, setArmed] = useState<ActKey | null>(null);
  useEffect(() => { if (open) setArmed(null); }, [open]);

  const top = topActions(doc.thread, view);
  const rows = listActions(doc, cfg, new Date(), view);
  const tap = (key: ActKey) => {
    const confirm = confirmText(key);
    if (confirm && armed !== key) { haptics.warning(); setArmed(key); return; }
    setArmed(null);
    onPick(key);
  };

  return (
    <BottomSheet open={open} onClose={onClose} title="Actions" label="Thread actions">
      <View style={s.top}>
        {top.map((a) => (
          <Pressable key={a.key} onPress={() => tap(a.key)} accessibilityRole="button" accessibilityLabel={a.a11y}
            style={({ pressed }) => [s.big, { borderColor: pal.line2, backgroundColor: pressed ? pal.pane : pal.card }]}>
            <Icon name={ICON[a.icon ?? ''] ?? 'check'} color={pal.fg} size={20} />
            <Text style={[s.bigLabel, { color: pal.fg }]}>{a.label}</Text>
          </Pressable>
        ))}
      </View>
      <ScrollView style={{ maxHeight: height * 0.55 }}>
        {rows.map((r) => {
          const on = armed === r.key;
          const confirm = confirmText(r.key);
          return (
            <ActionRow key={r.key} label={on && confirm ? confirm : r.label} a11y={on && confirm ? confirm : r.a11y}
              sub={on ? undefined : r.sub} danger={r.danger} armed={on} onPress={() => tap(r.key)} />
          );
        })}
      </ScrollView>
    </BottomSheet>
  );
}

const s = StyleSheet.create({
  top: { flexDirection: 'row', gap: 8, marginBottom: 10 },
  big: { flex: 1, minHeight: 68, borderRadius: 14, borderWidth: 1, alignItems: 'center', justifyContent: 'center', gap: 8, paddingVertical: 10, paddingHorizontal: 4 },
  bigLabel: { fontFamily: font.sansMedium, fontSize: 13, textAlign: 'center' },
});

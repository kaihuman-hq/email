// Sender sheet (tap a letter's avatar): name + address, "All mail from sender" (a `from:` search),
// Category (10 chips, one pick; tap the picked one again clears), Screen: Allow / Block.
import { useEffect, useState } from 'react';
import { Pressable, StyleSheet, Text, View } from 'react-native';
import { router } from 'expo-router';
import type { Who } from '../api/types';
import { useApi } from '../api/client';
import { usePalette } from '../actions/palette';
import { haptics } from '../actions/haptics';
import { showPill } from '../actions/pill';
import { ERROR_MS } from '../actions/pill-core.ts';
import { useConfig } from '../data/queries-triage';
import { font } from '../theme/tokens';
import { act } from '../ui/acts';
import { ActionRow } from './ActionRow';
import { BottomSheet, SheetButton } from './BottomSheet';

export function Sender({ open, onClose, who }: { open: boolean; onClose: () => void; who: Who | null }) {
  const api = useApi();
  const pal = usePalette();
  const cfg = useConfig();
  const [picked, setPicked] = useState<string | null>(null);
  const [auto, setAuto] = useState(false);
  const addr = who?.addr ?? '';
  // The sender's current category (manual or auto) is the picked chip when the sheet opens.
  useEffect(() => {
    setPicked(null); setAuto(false);
    if (!open || !addr) return;
    let live = true;
    api.senderCategory(addr).then((c) => {
      if (!live) return;
      setPicked(c.category ?? null);
      setAuto(c.source === 'auto');
    }).catch(() => {});
    return () => { live = false; };
  }, [api, addr, open]);

  const pick = (id: string) => {
    haptics.armed();
    const before = picked;
    const next = picked === id ? null : id;
    const wasAuto = auto;
    setPicked(next);
    setAuto(false);
    api.setCategory(addr, next).then((c) => {
      setPicked(c.category ?? null);
      setAuto(c.source === 'auto');
    }).catch(() => {
      setPicked(before);
      setAuto(wasAuto);
      haptics.warning();
      showPill({ kind: 'error', text: 'Could not set the category', ms: ERROR_MS });
    });
  };
  const screen = (decision: 'allow' | 'block') => {
    onClose();
    void act([{ op: 'screen', addr, decision }], decision === 'allow' ? 'Allowed' : 'Blocked');
  };

  return (
    <BottomSheet open={open} onClose={onClose} title={who ? (who.name || who.addr) : 'Sender'}>
      {who ? (
        <>
          <Text style={[s.addr, { color: pal.mut }]} selectable>{who.addr}</Text>
          <ActionRow label="All mail from sender" onPress={() => { onClose(); router.push(`/search?q=${encodeURIComponent(`from:${addr}`)}`); }} />
          <Text style={[s.head, { color: pal.mut }]} accessibilityRole="header">{auto ? 'Category · auto' : 'Category'}</Text>
          <View style={s.wrap} accessibilityRole="radiogroup" accessibilityLabel="Category">
            {(cfg.data?.categories ?? []).map((c) => {
              const on = picked === c.id;
              return (
                <Pressable key={c.id} onPress={() => pick(c.id)} accessibilityRole="radio" accessibilityLabel={c.label}
                  aria-checked={on} accessibilityState={{ checked: on, selected: on }}
                  style={({ pressed }) => [s.chip, { borderColor: on ? pal.acc : pal.line2, backgroundColor: on ? pal.accSub : pressed ? pal.pane : 'transparent' }]}>
                  <Text style={[s.chipText, { color: on ? pal.accText : pal.fg }]}>{c.label}</Text>
                </Pressable>
              );
            })}
          </View>
          <Text style={[s.head, { color: pal.mut }]} accessibilityRole="header">Screen</Text>
          <View style={s.buttons}>
            <SheetButton label="Allow" onPress={() => screen('allow')} />
            <SheetButton label="Block" onPress={() => screen('block')} />
          </View>
        </>
      ) : null}
    </BottomSheet>
  );
}

const s = StyleSheet.create({
  addr: { fontFamily: font.sans, fontSize: 15, marginBottom: 6 },
  head: { fontFamily: font.sansSemi, fontSize: 12, letterSpacing: 1.2, textTransform: 'uppercase', marginTop: 16, marginBottom: 8 },
  wrap: { flexDirection: 'row', flexWrap: 'wrap', gap: 8 },
  chip: { minHeight: 44, borderWidth: 1, borderRadius: 999, paddingHorizontal: 14, paddingVertical: 8, justifyContent: 'center' },
  chipText: { fontFamily: font.sansMedium, fontSize: 15 },
  buttons: { flexDirection: 'row', gap: 10 },
});

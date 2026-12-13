// Later sheet (R2 3.4): presets with their time under each, "Pick…" with a typed time and a live
// preview (parseWhen), and two wide buttons To do / Set aside.
import { useEffect, useMemo, useState } from 'react';
import { StyleSheet, Text, TextInput, View } from 'react-native';
import { usePalette } from '../actions/palette';
import { font } from '../theme/tokens';
import { formatFuture, parseWhen, presets, unix } from '../when-core.ts';
import { BottomSheet, SheetButton, SheetRow } from './BottomSheet';

export interface LaterProps {
  open: boolean;
  onClose: () => void;
  /** A time was chosen (unix seconds). */
  onPick: (until: number) => void;
  onTodo: () => void;
  onAside: () => void;
}

export function Later({ open, onClose, onPick, onTodo, onAside }: LaterProps) {
  const pal = usePalette();
  const [now, setNow] = useState(() => new Date());
  const [picking, setPicking] = useState(false);
  const [text, setText] = useState('');

  useEffect(() => {
    if (open) { setNow(new Date()); setPicking(false); setText(''); }
  }, [open]);

  const list = useMemo(() => presets(now), [now]);
  const typed = text.trim() ? parseWhen(text, now) : null;
  const pickTyped = () => { if (typed) onPick(unix(typed)); };

  return (
    <BottomSheet open={open} onClose={onClose} title="Later">
      {list.map((p) => (
        <SheetRow key={p.id} label={p.label} sub={formatFuture(p.at, now)} onPress={() => onPick(unix(p.at))} />
      ))}
      {picking ? (
        <View style={[s.pick, { borderBottomColor: pal.line }]}>
          <TextInput
            autoFocus
            value={text}
            onChangeText={setText}
            onSubmitEditing={pickTyped}
            returnKeyType="done"
            autoCapitalize="none"
            autoCorrect={false}
            placeholder="3h, fri 9, 2026-12-24"
            placeholderTextColor={pal.mut}
            accessibilityLabel="When"
            style={[s.input, { color: pal.fg, borderColor: pal.line2, backgroundColor: pal.pane }]}
          />
          <Text style={[s.preview, { color: typed ? pal.accText : pal.mut }]} accessibilityLiveRegion="polite">
            {typed ? formatFuture(typed, now) : text.trim() ? 'Not a time ahead' : 'Type a time'}
          </Text>
          {typed ? <SheetButton label={`Snooze until ${formatFuture(typed, now)}`} onPress={pickTyped} primary /> : null}
        </View>
      ) : (
        <SheetRow label="Pick…" onPress={() => setPicking(true)} />
      )}
      <View style={s.buttons}>
        <SheetButton label="To do" onPress={onTodo} />
        <SheetButton label="Set aside" onPress={onAside} />
      </View>
    </BottomSheet>
  );
}

const s = StyleSheet.create({
  pick: { paddingVertical: 12, gap: 8, borderBottomWidth: StyleSheet.hairlineWidth },
  input: { fontFamily: font.sans, fontSize: 17, borderWidth: 1, borderRadius: 12, paddingHorizontal: 14, minHeight: 48 },
  preview: { fontFamily: font.sansMedium, fontSize: 14 },
  buttons: { flexDirection: 'row', gap: 12, marginTop: 16 },
});

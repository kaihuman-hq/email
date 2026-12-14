// Remind me: Tomorrow / In 3 days / In a week (8:00 local), "Pick…" = a typed time (parseWhen),
// "Clear reminder" when one is set. `onPick(at)`: unix seconds, 0 clears.
import { useEffect, useState } from 'react';
import { StyleSheet, Text, TextInput, View } from 'react-native';
import { usePalette } from '../actions/palette';
import { font } from '../theme/tokens';
import { formatFuture, parseWhen, remindPresets, unix } from '../when-core.ts';
import { ActionRow } from './ActionRow';
import { BottomSheet, SheetButton } from './BottomSheet';

export function Remind({ open, onClose, current, onPick }: {
  open: boolean; onClose: () => void; current?: number; onPick: (at: number) => void;
}) {
  const pal = usePalette();
  const [typing, setTyping] = useState(false);
  const [text, setText] = useState('');
  useEffect(() => { if (open) { setTyping(false); setText(''); } }, [open]);
  const now = new Date();
  const parsed = parseWhen(text, now);
  return (
    <BottomSheet open={open} onClose={onClose} title="Remind me">
      {current ? <Text style={[s.note, { color: pal.mut }]}>{`Now: ${formatFuture(new Date(current * 1000), now)}`}</Text> : null}
      {remindPresets(now).map((p) => {
        const sub = formatFuture(p.at, now);
        return <ActionRow key={p.id} label={p.label} sub={sub} onPress={() => onPick(unix(p.at))} />;
      })}
      {typing ? (
        <View style={s.pick}>
          <TextInput value={text} onChangeText={setText} autoFocus placeholder="fri 9, 3d, 2026-12-24" placeholderTextColor={pal.mut}
            accessibilityLabel="Remind at" autoCapitalize="none" autoCorrect={false} returnKeyType="done"
            onSubmitEditing={() => { if (parsed) onPick(unix(parsed)); }}
            style={[s.input, { color: pal.fg, borderColor: pal.line2, backgroundColor: pal.pane }]} />
          <Text style={[s.note, { color: parsed ? pal.fg2 : pal.mut }]} accessibilityLiveRegion="polite">
            {text.trim() ? (parsed ? formatFuture(parsed, now) : 'Not a time ahead') : 'Type a day or a time'}
          </Text>
          <View style={s.row}>
            <SheetButton label="Set reminder" primary onPress={() => { if (parsed) onPick(unix(parsed)); }} />
          </View>
        </View>
      ) : <ActionRow label="Pick…" a11y="Pick a time" onPress={() => setTyping(true)} />}
      {current ? <ActionRow label="Clear reminder" danger onPress={() => onPick(0)} /> : null}
    </BottomSheet>
  );
}

const s = StyleSheet.create({
  note: { fontFamily: font.sans, fontSize: 14, paddingVertical: 6 },
  pick: { paddingTop: 10, gap: 4 },
  input: { fontFamily: font.sans, fontSize: 17, borderWidth: 1, borderRadius: 12, paddingHorizontal: 14, minHeight: 48 },
  row: { flexDirection: 'row', marginTop: 8 },
});

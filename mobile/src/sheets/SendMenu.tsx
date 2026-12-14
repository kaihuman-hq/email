// Send options: Send later (presets, "Pick…" with a typed time and live preview), and for replies
// and forwards "Send and Done" / "Send and Waiting". Picking a row sends at once.
import { useEffect, useMemo, useState } from 'react';
import { StyleSheet, Text, TextInput, View } from 'react-native';
import { usePalette } from '../actions/palette';
import { font } from '../theme/tokens';
import { formatFuture, parseWhen, presets, unix } from '../when-core.ts';
import { BottomSheet, SheetButton, SheetRow } from './BottomSheet';

export type SendChoice = { send_at: number; text: string } | { after: 'done' | 'waiting' };

export function SendMenu({ open, onClose, replyLike, onChoose }: {
  open: boolean; onClose: () => void; replyLike: boolean; onChoose: (c: SendChoice) => void;
}) {
  const pal = usePalette();
  const [now, setNow] = useState(() => new Date());
  const [picking, setPicking] = useState(false);
  const [text, setText] = useState('');
  useEffect(() => { if (open) { setNow(new Date()); setPicking(false); setText(''); } }, [open]);

  const list = useMemo(() => presets(now), [now]);
  const typed = text.trim() ? parseWhen(text, now) : null;
  const at = (d: Date) => onChoose({ send_at: unix(d), text: `Scheduled · ${formatFuture(d, now)}` });

  return (
    <BottomSheet open={open} onClose={onClose} title="Send">
      <Text style={[s.cap, { color: pal.mut }]} accessibilityRole="header">Send later</Text>
      {list.map((p) => <SheetRow key={p.id} label={p.label} sub={formatFuture(p.at, now)} onPress={() => at(p.at)} />)}
      {picking ? (
        <View style={[s.pick, { borderBottomColor: pal.line }]}>
          <TextInput autoFocus value={text} onChangeText={setText} onSubmitEditing={() => { if (typed) at(typed); }} returnKeyType="done"
            autoCapitalize="none" autoCorrect={false} placeholder="3h, fri 9, 2026-12-24" placeholderTextColor={pal.mut}
            accessibilityLabel="Delivery time" style={[s.input, { color: pal.fg, borderColor: pal.line2, backgroundColor: pal.pane }]} />
          <Text style={[s.preview, { color: typed ? pal.accText : pal.mut }]} accessibilityLiveRegion="polite">
            {typed ? formatFuture(typed, now) : text.trim() ? 'Not a time ahead' : 'Type a time'}
          </Text>
          {typed ? <SheetButton label={`Send ${formatFuture(typed, now)}`} onPress={() => at(typed)} primary /> : null}
        </View>
      ) : <SheetRow label="Pick…" onPress={() => setPicking(true)} />}
      {replyLike ? (
        <>
          <SheetRow label="Send and Done" onPress={() => onChoose({ after: 'done' })} />
          <SheetRow label="Send and Waiting" onPress={() => onChoose({ after: 'waiting' })} />
        </>
      ) : null}
    </BottomSheet>
  );
}

const s = StyleSheet.create({
  cap: { fontFamily: font.sansMedium, fontSize: 12, letterSpacing: 0.6, textTransform: 'uppercase', paddingTop: 4, paddingBottom: 4 },
  pick: { paddingVertical: 12, gap: 8, borderBottomWidth: StyleSheet.hairlineWidth },
  input: { fontFamily: font.sans, fontSize: 17, borderWidth: 1, borderRadius: 12, paddingHorizontal: 14, minHeight: 48 },
  preview: { fontFamily: font.sansMedium, fontSize: 14 },
});

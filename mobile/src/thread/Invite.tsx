// Invite card at the top of a thread: title, when, where; Accept / Maybe / Decline (current answer
// pressed). The answer is not undoable (it went out), so the first tap arms ("Tap again to accept",
// ~4 s) and a second tap on the same option sends; the pill's Undo only moves the thread back.
import { useEffect, useRef, useState } from 'react';
import { Pressable, StyleSheet, View } from 'react-native';
import type { Invite as InviteDoc, RsvpAnswer } from '../api/types';
import { useApi } from '../api/client';
import { haptics } from '../actions/haptics';
import { showPill } from '../actions/pill';
import { ERROR_MS, INFO_MS, UNDO_MS } from '../actions/pill-core.ts';
import { queryClient } from '../data/cache';
import { gutter, useTheme } from '../theme';
import { T } from '../ui/T';
import { ANSWERS, answerWord, confirmAnswerText, inviteMode, inviteWhen, rsvpPill, rsvpUndo } from './invite-core.ts';

const ARM_MS = 4000;

export function Invite({ id, inv }: { id: string; inv: InviteDoc }) {
  const { c } = useTheme();
  const api = useApi();
  const [answer, setAnswer] = useState<RsvpAnswer | undefined>(inv.answer);
  const [busy, setBusy] = useState(false);
  const [armed, setArmed] = useState<RsvpAnswer | null>(null);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  useEffect(() => { setAnswer(inv.answer); }, [inv.answer]);
  useEffect(() => () => { if (timer.current) clearTimeout(timer.current); }, []);
  const disarm = () => { if (timer.current) clearTimeout(timer.current); timer.current = null; setArmed(null); };
  const arm = (a: RsvpAnswer) => {
    if (timer.current) clearTimeout(timer.current);
    setArmed(a);
    haptics.warning();
    timer.current = setTimeout(() => { timer.current = null; setArmed(null); }, ARM_MS);
  };
  const tap = (a: RsvpAnswer) => {
    if (busy || a === answer) return;
    if (armed !== a) { arm(a); return; }
    disarm();
    void pick(a);
  };
  const mode = inviteMode(inv);

  const pick = async (a: RsvpAnswer) => {
    if (busy || a === answer) return;
    const before = answer;
    setAnswer(a);
    setBusy(true);
    try {
      const out = await api.rsvp(id, a);
      haptics.success();
      const text = rsvpPill(out.answer, out.moved);
      const undo = rsvpUndo(id, out.moved);
      if (undo) showPill({ kind: 'undo', text, undo, hidden: [], label: text, ms: UNDO_MS });
      else showPill({ kind: 'info', text, ms: INFO_MS });
      for (const k of [['thread', id], ['list'], ['home']]) queryClient.invalidateQueries({ queryKey: k });
    } catch {
      setAnswer(before);
      haptics.warning();
      showPill({ kind: 'error', text: 'Answer not sent', ms: ERROR_MS });
    } finally {
      setBusy(false);
    }
  };

  return (
    <View style={[s.card, { backgroundColor: c.card, borderColor: c.line }]}>
      <T v="eyebrow" c="mut">Invitation</T>
      <T v="headline" accessibilityRole="header">{inv.title || '(no title)'}</T>
      <T v="meta" c="fg2">{inviteWhen(inv, new Date().getTimezoneOffset())}</T>
      {inv.where ? <T v="meta" c="mut">{inv.where}</T> : null}
      {mode === 'cancelled' ? <T v="meta" weight="semi" c="bad">Cancelled</T> : null}
      {mode === 'readonly' ? <T v="meta" c="mut">{answer ? `Your answer: ${answerWord(answer)}` : 'No answer needed'}</T> : null}
      {mode === 'answer' ? (
        <View style={[s.seg, { borderColor: c.line2 }]} accessibilityRole="radiogroup" accessibilityLabel="Your answer">
          {ANSWERS.map((o, i) => {
            const on = answer === o.answer;
            const hot = armed === o.answer;
            return (
              <Pressable key={o.answer} onPress={() => tap(o.answer)} accessibilityRole="radio" accessibilityLabel={o.label}
                accessibilityHint={hot ? confirmAnswerText(o.answer) : undefined}
                aria-checked={on} accessibilityState={{ checked: on, selected: on, disabled: busy }}
                style={({ pressed }) => [s.opt, i ? { borderLeftWidth: StyleSheet.hairlineWidth * 2, borderLeftColor: c.line2 } : null,
                  { backgroundColor: on ? c.acc : hot ? c.accSub : pressed ? c.pane : 'transparent' }]}>
                <T v="ui" style={{ color: on ? c.onAcc : hot ? c.accText : c.fg }} center>{o.label}</T>
              </Pressable>
            );
          })}
        </View>
      ) : null}
      {mode === 'answer' && armed ? (
        <T v="meta" weight="semi" c="accText" center accessibilityLiveRegion="polite">{confirmAnswerText(armed)}</T>
      ) : null}
    </View>
  );
}

const s = StyleSheet.create({
  card: { marginHorizontal: gutter, marginTop: 16, borderRadius: 16, borderWidth: 1, padding: 16, gap: 6 },
  seg: { flexDirection: 'row', borderWidth: 1, borderRadius: 12, overflow: 'hidden', marginTop: 10 },
  opt: { flex: 1, minHeight: 44, alignItems: 'center', justifyContent: 'center', paddingVertical: 8, paddingHorizontal: 4 },
});

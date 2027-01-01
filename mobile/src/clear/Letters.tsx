// A thread as letters on paper (Thread screen and Clear's reader). The newest message and every
// unread one read like a letter: serif sender, generous body. Older read ones are quiet lines on a
// thin timeline rail; a long run of them is a paper "stack edge" ("8 earlier") that opens in place.
// Which is which: fold-core.ts. No `entering=` / `layout=` (web scroll); state changes just render.
import { useMemo, useState } from 'react';
import { Pressable, StyleSheet, View } from 'react-native';
import type { Msg } from '../api/types';
import { foldDate } from '../time-core';
import { gutter, useTheme } from '../theme';
import { BodyText } from '../ui/BodyText';
import { Hairline } from '../ui/Hairline';
import { Icon } from '../ui/Icon';
import { T } from '../ui/T';
import { Tile } from '../ui/Tile';
import { AttChip } from '../thread/AttChip';
import { nowS, tzo } from '../ui/clock';
import { excerpt, foldPlan, names, type Segment } from './fold-core.ts';

export const who = (m: Msg) => (m.from.mine ? 'You' : m.from.name || m.from.addr);
const when = (at: number) => foldDate(at, nowS(), tzo());

/** Rail column: lines up with the letter's tile. */
const RAIL = 34;

export function Chip({ text, icon, tone = 'mut' }: { text: string; icon?: 'clip'; tone?: 'mut' | 'accText' | 'warn' }) {
  const { c } = useTheme();
  return (
    <View style={{ flexDirection: 'row', alignItems: 'center', gap: 6, borderRadius: 999, borderWidth: 1, borderColor: c.line,
      paddingHorizontal: 12, paddingVertical: 6, maxWidth: '100%' }}>
      {icon ? <Icon name={icon} color={c.mut} size={12} /> : null}
      <T v="small" weight="medium" c={tone} numberOfLines={1} style={{ flexShrink: 1 }}>{text}</T>
    </View>
  );
}

export function Notice({ text, action, onPress }: { text: string; action: string; onPress: () => void }) {
  const { c } = useTheme();
  return (
    <Pressable onPress={onPress} accessibilityRole="button" accessibilityLabel={`${text}. ${action}`}
      style={({ pressed }) => ({ flexDirection: 'row', alignItems: 'center', gap: 10, paddingVertical: 10, paddingHorizontal: 14,
        borderRadius: 14, backgroundColor: c.pane, borderWidth: StyleSheet.hairlineWidth * 2, borderColor: c.line, opacity: pressed ? 0.7 : 1 })}>
      <T v="meta" c="mut" style={{ flex: 1 }}>{text}</T>
      <T v="meta" weight="semi" c="accText">{action}</T>
    </Pressable>
  );
}

export function trackerText(trackers: string[]) {
  return `Tracker stopped · ${trackers[0]}${trackers.length > 1 ? ` +${trackers.length - 1}` : ''}`;
}

/** An open message: a letter. */
function Letter({ m, onOriginal, onFold, onSender, fresh }: {
  m: Msg; onOriginal?: () => void; onFold?: () => void; onSender?: () => void; fresh: boolean;
}) {
  const { c } = useTheme();
  const to = m.to.length ? `to ${m.to.slice(0, 2).join(', ')}${m.to.length > 2 ? ` +${m.to.length - 2}` : ''}` : '';
  const head = (
    <View style={{ flexDirection: 'row', alignItems: 'center', gap: 12 }}>
      {onSender ? (
        <Pressable onPress={onSender} accessibilityRole="button" accessibilityLabel={`About ${who(m)}`} hitSlop={5}
          style={{ minWidth: 44, minHeight: 44, alignItems: 'center', justifyContent: 'center', marginHorizontal: -5 }}>
          <Tile tile={m.from.tile} addr={m.from.addr} name={m.from.name} size={RAIL} />
        </Pressable>
      ) : <Tile tile={m.from.tile} addr={m.from.addr} name={m.from.name} size={RAIL} />}
      <View style={{ flex: 1, gap: 2 }}>
        <View style={{ flexDirection: 'row', alignItems: 'baseline', gap: 8 }}>
          <T v="headline" numberOfLines={1} style={{ flexShrink: 1 }}>{who(m)}</T>
          <View style={{ flex: 1 }} />
          {fresh ? <View style={[s.dot, { backgroundColor: c.mark, borderWidth: 1, borderColor: c.markEdge }]} accessibilityLabel="Unread" /> : null}
          <T v="meta" c="mut">{when(m.at)}</T>
        </View>
        <T v="meta" c="mut" numberOfLines={1}>{m.from.mine ? to : `${m.from.addr}${to ? `  ·  ${to}` : ''}`}</T>
      </View>
    </View>
  );
  return (
    <View style={{ paddingHorizontal: gutter, paddingTop: 22, paddingBottom: 28, gap: 18 }}>
      {onFold ? (
        <Pressable onPress={onFold} accessibilityRole="button" accessibilityLabel={`${who(m)}, ${when(m.at)}. Fold message`}>{head}</Pressable>
      ) : head}
      {m.trackers.length ? <View style={{ flexDirection: 'row' }}><Chip tone="warn" text={trackerText(m.trackers)} /></View> : null}
      {m.has_html && onOriginal ? <Notice text="This mail has a designed version." action="Show original" onPress={onOriginal} /> : null}
      <View style={{ paddingRight: 4 }}><BodyText text={m.text} /></View>
      {m.attachments.length ? (
        <View style={{ flexDirection: 'row', flexWrap: 'wrap', gap: 8 }}>
          {m.attachments.map((a) => <AttChip key={a.n} msgId={m.id} a={a} />)}
        </View>
      ) : null}
    </View>
  );
}

/** A folded message: one quiet line on the rail (name, date, first words). */
function Line({ m, onPress }: { m: Msg; onPress: () => void }) {
  const { c } = useTheme();
  const text = excerpt(m.text, 120);
  return (
    <Pressable onPress={onPress} accessibilityRole="button" accessibilityLabel={`${who(m)}, ${when(m.at)}. Show message`}
      style={({ pressed }) => [s.line, { opacity: pressed ? 0.6 : 1 }]}>
      <View style={s.rail}>
        <View style={[s.railRule, { backgroundColor: c.line }]} />
        <View style={[s.railDot, m.from.mine
          ? { borderColor: c.acc, backgroundColor: c.bg }
          : { borderColor: c.line2, backgroundColor: c.line2 }]} />
      </View>
      <View style={{ flex: 1, gap: 2, paddingVertical: 10 }}>
        <View style={{ flexDirection: 'row', alignItems: 'baseline', gap: 8 }}>
          <T v="row2" weight="medium" c="fg2" numberOfLines={1} style={{ flexShrink: 1 }}>{who(m)}</T>
          <View style={{ flex: 1 }} />
          <T v="small" c="mut">{when(m.at)}</T>
        </View>
        {text ? <T v="row2" c="mut" numberOfLines={1}>{text}</T> : null}
      </View>
    </Pressable>
  );
}

/** A run of earlier messages: the edge of a small paper stack, "8 earlier · Dana, You". */
function StackEdge({ msgs, onPress }: { msgs: Msg[]; onPress: () => void }) {
  const { c } = useTheme();
  const ppl = names(msgs.map(who));
  const tiles = useMemo(() => {
    const out: Msg[] = [];
    for (const m of msgs) if (!out.some((o) => who(o) === who(m))) out.push(m);
    return out.slice(0, 3);
  }, [msgs]);
  const label = `${msgs.length} earlier`;
  return (
    <Pressable onPress={onPress} accessibilityRole="button" accessibilityLabel={`${label} messages. Show them`}
      style={({ pressed }) => [s.edgeWrap, { opacity: pressed ? 0.7 : 1 }]}>
      <View style={[s.sheet2, { backgroundColor: c.pane, borderColor: c.line }]} />
      <View style={[s.sheet1, { backgroundColor: c.pane, borderColor: c.line }]} />
      <View style={[s.edge, { backgroundColor: c.pane, borderColor: c.line }]}>
        <View style={{ flexDirection: 'row' }}>
          {tiles.map((m, i) => (
            <View key={m.id} style={{ marginLeft: i ? -8 : 0, borderRadius: 99, backgroundColor: c.pane }}>
              <Tile tile={m.from.tile} addr={m.from.addr} name={m.from.name} size={24} />
            </View>
          ))}
        </View>
        <T v="row2" c="mut" numberOfLines={1} style={{ flex: 1 }}>
          <T v="row2" weight="semi" c="fg2">{label}</T>
          {`  ·  ${ppl.shown.join(', ')}${ppl.more ? ` +${ppl.more}` : ''}`}
        </T>
        <T v="meta" weight="semi" c="accText">Show</T>
      </View>
    </Pressable>
  );
}

export function Letters({ messages, onOriginal, onSender }: {
  messages: Msg[]; onOriginal?: (id: string) => void;
  /** Tap on a letter's avatar (thread screen: the Sender sheet); none = not pressable. */
  onSender?: (m: Msg) => void;
}) {
  const [opened, setOpened] = useState<Set<string>>(new Set());
  const [expanded, setExpanded] = useState<Set<string>>(new Set());
  const byId = useMemo(() => new Map(messages.map((m) => [m.id, m])), [messages]);
  const plan = useMemo(() => foldPlan(messages, opened, expanded), [messages, opened, expanded]);
  const lastId = messages[messages.length - 1]?.id;
  const add = (set: typeof setOpened, id: string) => set((x) => new Set(x).add(id));
  const fold = (id: string) => setOpened((x) => { const n = new Set(x); n.delete(id); return n; });

  return (
    <View>
      {plan.map((seg: Segment, i) => {
        const prev = plan[i - 1];
        const rule = i > 0 && (seg.kind === 'open' || prev?.kind === 'open');
        let body;
        if (seg.kind === 'stack') {
          body = <StackEdge msgs={seg.ids.map((id) => byId.get(id)!).filter(Boolean)} onPress={() => add(setExpanded, seg.key)} />;
        } else {
          const m = byId.get(seg.id);
          if (!m) return null;
          body = seg.kind === 'open'
            ? <Letter m={m} fresh={!m.read}
                onOriginal={onOriginal ? () => onOriginal(m.id) : undefined}
                onSender={onSender ? () => onSender(m) : undefined}
                onFold={m.id !== lastId && m.read && opened.has(m.id) ? () => fold(m.id) : undefined} />
            : <Line m={m} onPress={() => add(setOpened, m.id)} />;
        }
        return (
          <View key={seg.kind === 'stack' ? `s:${seg.key}` : seg.id}>
            {rule ? <Hairline inset={gutter} right={gutter} /> : null}
            {body}
          </View>
        );
      })}
    </View>
  );
}

const s = StyleSheet.create({
  dot: { width: 7, height: 7, borderRadius: 4, alignSelf: 'center' },
  line: { flexDirection: 'row', gap: 12, paddingHorizontal: gutter, minHeight: 56 },
  rail: { width: RAIL, alignItems: 'center' },
  railRule: { position: 'absolute', top: 0, bottom: 0, width: StyleSheet.hairlineWidth * 2 },
  railDot: { width: 9, height: 9, borderRadius: 5, borderWidth: 1.5, marginTop: 15 },
  edgeWrap: { marginHorizontal: gutter, marginTop: 14, marginBottom: 22 },
  edge: { flexDirection: 'row', alignItems: 'center', gap: 12, borderRadius: 14, borderWidth: StyleSheet.hairlineWidth * 2,
    paddingHorizontal: 14, paddingVertical: 12 },
  sheet1: { position: 'absolute', left: 7, right: 7, bottom: -5, height: 20, borderRadius: 12, borderWidth: StyleSheet.hairlineWidth * 2 },
  sheet2: { position: 'absolute', left: 15, right: 15, bottom: -10, height: 20, borderRadius: 10, borderWidth: StyleSheet.hairlineWidth * 2 },
});

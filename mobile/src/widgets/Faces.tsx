// RN stand-ins of the SwiftUI widgets (targets/widget/*Views.swift), for the web preview route only.
// Same layout, texts and tokens; sizes are iPhone points (6.1" phone).
import { Text, View, type TextStyle, type ViewStyle } from 'react-native';
import { font, type Palette } from '../theme/tokens';
import { Ring } from '../ui/Ring';
import { agendaTime, headline, rowTime } from '../time-core';
import {
  screenerText, streakText, unreadText, inlineText, zeroFill, type Snapshot, type WidgetEvent, type WidgetTop,
} from './snapshot-core';

export type Family = 'small' | 'medium' | 'large' | 'circular' | 'rectangular' | 'inline';
export const SIZE: Record<Family, { w: number; h: number }> = {
  small: { w: 158, h: 158 }, medium: { w: 338, h: 158 }, large: { w: 338, h: 354 },
  circular: { w: 72, h: 72 }, rectangular: { w: 160, h: 72 }, inline: { w: 260, h: 22 },
};

const tz = () => new Date().getTimezoneOffset();
const serif = (size: number, c: string, extra: TextStyle = {}): TextStyle => ({ fontFamily: font.serif, fontSize: size, color: c, ...extra });
const sans = (size: number, c: string, w: 'r' | 'm' | 's' = 'r', extra: TextStyle = {}): TextStyle => ({
  fontFamily: w === 's' ? font.sansSemi : w === 'm' ? font.sansMedium : font.sans, fontSize: size, color: c, ...extra,
});
const one = { numberOfLines: 1 } as const;

function Card({ c, f, children, style }: { c: Palette; f: Family; children: React.ReactNode; style?: ViewStyle }) {
  const { w, h } = SIZE[f];
  return (
    <View style={[{ width: w, height: h, borderRadius: 22, backgroundColor: c.card, padding: 16, overflow: 'hidden',
      boxShadow: '0px 1px 2px rgba(0,0,0,0.06), 0px 8px 24px rgba(0,0,0,0.10)' }, style]}>
      {children}
    </View>
  );
}

const Caption = ({ c, text }: { c: Palette; text: string }) =>
  <Text {...one} style={sans(10, c.mut, 's', { letterSpacing: 0.8, textTransform: 'uppercase' })}>{text}</Text>;

const Dot = ({ c, on }: { c: Palette; on: boolean }) =>
  <View style={{ width: 6, height: 6, borderRadius: 3, backgroundColor: on ? c.mark : 'transparent', marginTop: 6 }} />;

function TopRow({ c, t, now }: { c: Palette; t: WidgetTop; now: number }) {
  return (
    <View style={{ flexDirection: 'row', gap: 6 }}>
      <Dot c={c} on={t.unread} />
      <View style={{ flex: 1 }}>
        <View style={{ flexDirection: 'row', alignItems: 'baseline' }}>
          <Text {...one} style={[serif(14, c.fg, { fontFamily: t.unread ? font.serifMedium : font.serif }), { flex: 1 }]}>{t.from}</Text>
          <Text style={sans(10, c.mut, 'r', { fontVariant: ['tabular-nums'] })}>{rowTime(t.at, now, tz())}</Text>
        </View>
        <Text {...one} style={sans(11, c.fg2)}>{t.subject}</Text>
      </View>
    </View>
  );
}

function EventRow({ c, ev, now }: { c: Palette; ev: WidgetEvent; now: number }) {
  return (
    <View style={{ flexDirection: 'row', gap: 8, alignItems: 'baseline' }}>
      <Text {...one} style={sans(11, c.acc, 'm', { width: 96, fontVariant: ['tabular-nums'] })}>{agendaTime(ev, now, tz())}</Text>
      <View style={{ flex: 1 }}>
        <Text {...one} style={serif(14, c.fg)}>{ev.title}</Text>
        {ev.where ? <Text {...one} style={sans(10, c.mut)}>{ev.where}</Text> : null}
      </View>
    </View>
  );
}

const big = (c: Palette, size: number) => serif(size, c.fg, { fontFamily: font.serifLight, lineHeight: size * 1.05 });

export function InboxSmall({ c, s }: { c: Palette; s: Snapshot }) {
  return (
    <Card c={c} f="small">
      <Caption c={c} text="Needs answer" />
      <View style={{ flex: 1, justifyContent: 'center' }}>
        <Text style={big(c, 52)}>{s.needs_answer.total}</Text>
        <Text style={sans(13, s.needs_answer.unread ? c.acc : c.mut, 'm')}>{unreadText(s)}</Text>
      </View>
      <Text {...one} style={sans(11, c.mut)}>{screenerText(s)}</Text>
    </Card>
  );
}

export function InboxMedium({ c, s, now }: { c: Palette; s: Snapshot; now: number }) {
  return (
    <Card c={c} f="medium" style={{ flexDirection: 'row', gap: 14 }}>
      <View style={{ width: 96 }}>
        <Caption c={c} text="Needs answer" />
        <Text style={big(c, 44)}>{s.needs_answer.total}</Text>
        <Text style={sans(12, s.needs_answer.unread ? c.acc : c.mut, 'm')}>{unreadText(s)}</Text>
        <View style={{ flex: 1 }} />
        <Text numberOfLines={2} style={sans(11, c.mut)}>{screenerText(s)}</Text>
      </View>
      <View style={{ width: 1, backgroundColor: c.line }} />
      <View style={{ flex: 1, gap: 8 }}>
        <Caption c={c} text="Needs you" />
        {s.top.length ? s.top.map((t) => <TopRow key={t.id} c={c} t={t} now={now} />)
          : <Text style={serif(15, c.mut, { fontFamily: font.serifItalic, marginTop: 24 })}>Nothing needs you</Text>}
      </View>
    </Card>
  );
}

function TodayHead({ c, s, now }: { c: Palette; s: Snapshot; now: number }) {
  const h = headline(now, tz());
  return (
    <View style={{ flexDirection: 'row', alignItems: 'baseline' }}>
      <Text {...one} style={[serif(17, c.fg, { fontFamily: font.serifMedium }), { flex: 1 }]}>{`${h.weekday} ${h.day} ${h.month}`}</Text>
      <Text style={sans(11, s.zero.done_today ? c.acc : c.mut, 's')}>{`${s.zero.done_today ? '✓' : '🔥'} ${s.zero.streak || '–'}`}</Text>
    </View>
  );
}

function Agenda({ c, s, now, max }: { c: Palette; s: Snapshot; now: number; max: number }) {
  if (!s.agenda.length) return <Text style={serif(14, c.mut, { fontFamily: font.serifItalic })}>No more events today</Text>;
  return <View style={{ gap: 6 }}>{s.agenda.slice(0, max).map((e) => <EventRow key={`${e.start}${e.title}`} c={c} ev={e} now={now} />)}</View>;
}

function CountsLine({ c, s }: { c: Palette; s: Snapshot }) {
  const stat = (n: number, label: string, hot: boolean) => (
    <View key={label} style={{ flexDirection: 'row', alignItems: 'baseline', gap: 3 }}>
      <Text style={serif(15, hot ? c.acc : c.fg, { fontFamily: font.serifMedium })}>{n}</Text>
      <Text style={sans(10, c.mut)}>{label}</Text>
    </View>
  );
  return (
    <View style={{ flexDirection: 'row', gap: 10 }}>
      {stat(s.needs_answer.total, 'need answer', s.needs_answer.unread > 0)}
      {stat(s.screener.senders, 'to screen', false)}
      {stat(s.waiting.total, 'waiting', false)}
    </View>
  );
}

export function TodayMedium({ c, s, now }: { c: Palette; s: Snapshot; now: number }) {
  return (
    <Card c={c} f="medium" style={{ gap: 8 }}>
      <TodayHead c={c} s={s} now={now} />
      <Agenda c={c} s={s} now={now} max={2} />
      <View style={{ flex: 1 }} />
      <CountsLine c={c} s={s} />
    </Card>
  );
}

export function TodayLarge({ c, s, now }: { c: Palette; s: Snapshot; now: number }) {
  return (
    <Card c={c} f="large" style={{ gap: 10 }}>
      <TodayHead c={c} s={s} now={now} />
      <Caption c={c} text="Agenda" />
      <Agenda c={c} s={s} now={now} max={3} />
      <View style={{ height: 1, backgroundColor: c.line }} />
      <Caption c={c} text="Needs you" />
      {s.top.length ? s.top.map((t) => <TopRow key={t.id} c={c} t={t} now={now} />)
        : <Text style={serif(14, c.mut, { fontFamily: font.serifItalic })}>Nothing needs you</Text>}
      <View style={{ flex: 1 }} />
      <CountsLine c={c} s={s} />
    </Card>
  );
}

export function ZeroSmall({ c, s }: { c: Palette; s: Snapshot }) {
  return (
    <Card c={c} f="small" style={{ alignItems: 'center', gap: 6 }}>
      <Ring size={96} stroke={7} progress={zeroFill(s)} color={c.acc} track={c.line}>
        <Text style={big(c, 28)}>{s.open}</Text>
        <Text style={sans(10, c.mut)}>{s.open ? 'open' : 'zero'}</Text>
      </Ring>
      <Text style={sans(11, s.zero.done_today ? c.acc : c.fg2, 's')}>{`${s.zero.done_today ? '✓' : '🔥'} ${streakText(s)}`}</Text>
    </Card>
  );
}

// Lock Screen: monochrome on the wallpaper, like iOS renders accessory widgets.
const LOCK = '#ffffff';
const lockBg = 'rgba(255,255,255,0.16)';

export function InboxCircular({ s }: { s: Snapshot }) {
  return (
    <View style={{ width: 72, height: 72, borderRadius: 36, backgroundColor: lockBg, alignItems: 'center', justifyContent: 'center' }}>
      <Text style={sans(11, LOCK, 's')}>✉</Text>
      <Text style={serif(22, LOCK, { fontFamily: font.serifMedium })}>{s.needs_answer.total}</Text>
    </View>
  );
}

export function ZeroCircular({ s }: { s: Snapshot }) {
  return (
    <Ring size={72} stroke={6} progress={zeroFill(s)} color={LOCK} track={lockBg}>
      <Text style={sans(10, LOCK)}>🔥</Text>
      <Text style={serif(18, LOCK, { fontFamily: font.serifMedium })}>{s.zero.streak}</Text>
    </Ring>
  );
}

export function InboxRectangular({ s, now }: { s: Snapshot; now: number }) {
  const ev = s.agenda[0];
  return (
    <View style={{ width: SIZE.rectangular.w, height: SIZE.rectangular.h, justifyContent: 'center' }}>
      <Text {...one} style={sans(15, LOCK, 's')}>{`${s.needs_answer.total} need answer`}</Text>
      <Text {...one} style={sans(12, LOCK)}>{screenerText(s)}</Text>
      <Text {...one} style={sans(12, LOCK)}>{ev ? `${agendaTime(ev, now, tz())} ${ev.title}` : s.zero.streak ? `Streak ${streakText(s)}` : unreadText(s)}</Text>
    </View>
  );
}

export function InboxInline({ s }: { s: Snapshot }) {
  return <Text {...one} style={[sans(14, LOCK, 'm'), { width: SIZE.inline.w, height: SIZE.inline.h }]}>{`✉ ${inlineText(s)}`}</Text>;
}

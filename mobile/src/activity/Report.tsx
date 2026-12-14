// Report cards: yesterday and the last 7 days.
import { View } from 'react-native';
import type { Report as R } from '../api/types-manage';
import { gutter } from '../theme';
import { Card } from '../ui/Card';
import { Hairline } from '../ui/Hairline';
import { T } from '../ui/T';

const n = (v: number) => v.toLocaleString('en-US');

function Stat({ label, value }: { label: string; value: number }) {
  return (
    <View accessible accessibilityLabel={`${label}: ${n(value)}`} style={{ width: '33.3%', paddingVertical: 8, gap: 1 }}>
      <T v="headline">{n(value)}</T>
      <T v="small" c="mut">{label}</T>
    </View>
  );
}

export function Report({ title, r }: { title: string; r: R }) {
  return (
    <Card title={title}>
      <View style={{ paddingHorizontal: gutter - 4, paddingTop: 6, paddingBottom: 14 }}>
        {r.compare ? <T v="meta" c="fg2" style={{ marginBottom: 6 }}>{r.compare}</T> : null}
        <View style={{ flexDirection: 'row', flexWrap: 'wrap' }}>
          <Stat label="Received" value={r.received} />
          <Stat label="Sent" value={r.sent} />
          <Stat label="Archived" value={r.archived} />
          <Stat label="Deleted" value={r.deleted} />
          <Stat label="Spam" value={r.spam} />
          <Stat label="Rules" value={r.rules} />
        </View>
        {r.top.length ? (
          <View style={{ marginTop: 8 }}>
            <Hairline />
            <T v="eyebrow" c="mut" style={{ marginTop: 12, marginBottom: 4 }}>Top senders</T>
            {r.top.slice(0, 5).map((t) => (
              <View key={t.addr} accessible accessibilityLabel={`${t.name || t.addr}, ${t.n} emails`}
                style={{ flexDirection: 'row', alignItems: 'center', minHeight: 36, gap: 10 }}>
                <T v="row2" numberOfLines={1} style={{ flex: 1 }}>{t.name || t.addr}</T>
                <T v="time" c="mut">{n(t.n)}</T>
              </View>
            ))}
            {r.others ? <T v="small" c="mut">{`+${n(r.others.n)} emails from ${n(r.others.senders)} others`}</T> : null}
          </View>
        ) : null}
      </View>
    </Card>
  );
}

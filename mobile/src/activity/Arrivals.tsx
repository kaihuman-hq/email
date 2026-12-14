// Arrivals: a plain bar chart of mail per bucket with one spoken summary.
import { View } from 'react-native';
import { useTheme } from '../theme';
import { Card } from '../ui/Card';
import { T } from '../ui/T';
import type { ActivityRange } from '../api/types-manage';

const NAME: Record<ActivityRange, string> = { '24h': 'last 24 hours', '7d': 'last 7 days', '4w': 'last 4 weeks' };

export function Arrivals({ points, range }: { points: [number, number][]; range: ActivityRange }) {
  const { c, fontScale } = useTheme();
  const total = points.reduce((s, p) => s + p[1], 0);
  const max = Math.max(1, ...points.map((p) => p[1]));
  const peak = points.reduce((b, p) => (p[1] > b[1] ? p : b), [0, 0] as [number, number]);
  const h = 84 * Math.min(Math.max(fontScale, 1), 1.4);
  const label = `Arrivals, ${NAME[range]}: ${total} ${total === 1 ? 'email' : 'emails'}${peak[1] ? `, busiest bucket ${peak[1]}` : ''}`;
  return (
    <Card title="Arrivals" aside={String(total)}>
      <View accessible accessibilityRole="image" accessibilityLabel={label}
        style={{ height: h, flexDirection: 'row', alignItems: 'flex-end', gap: 2, paddingHorizontal: 18, paddingTop: 12, marginBottom: 16 }}>
        {points.length === 0 ? <T v="meta" c="mut">No mail in this range.</T> : points.map((p, i) => (
          <View key={i} style={{ flex: 1, height: Math.max(2, (p[1] / max) * (h - 12)), borderRadius: 2,
            backgroundColor: p[1] ? c.acc : c.line2, opacity: p[1] ? 1 : 0.6 }} />
        ))}
      </View>
    </Card>
  );
}

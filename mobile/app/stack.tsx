// A stack: the same list, filtered to one stack's threads.
import { View } from 'react-native';
import { useLocalSearchParams } from 'expo-router';
import { goBack } from '../src/nav/back';
import { gutter, useTheme } from '../src/theme';
import { Dock, useDockHider } from '../src/ui/Dock';
import { MailList } from '../src/ui/MailList';
import { T } from '../src/ui/T';
import { StatusScrim, TopActions } from '../src/ui/TopActions';
import { VIEW_TITLE, isView } from '../src/ui/views';

export default function StackScreen() {
  const { c } = useTheme();
  const p = useLocalSearchParams<{ key: string; view?: string; title?: string }>();
  const view = isView(p.view) ? p.view : 'needs-answer';
  const { hidden, onScroll } = useDockHider();
  const back = () => goBack('/list');
  return (
    <View style={{ flex: 1, backgroundColor: c.bg }}>
      <MailList view={view} stack={p.key} onScroll={onScroll} emptyText="This stack is empty."
        header={(total, select) => (
          <View>
            <TopActions onBack={back} backLabel={`Back to ${VIEW_TITLE[view]}`} right={select} />
            <View style={{ paddingHorizontal: gutter, paddingTop: 4, paddingBottom: 18, gap: 4 }}>
              <T v="eyebrow" c="mut">{`Stack · ${VIEW_TITLE[view]}`}</T>
              <T v="display" style={{ fontSize: 34, lineHeight: 40, letterSpacing: -0.6 }}>{p.title || p.key}</T>
              {typeof total === 'number' ? <T v="lede" c="mut" style={{ fontSize: 17, lineHeight: 23 }}>{`${total} ${total === 1 ? 'conversation' : 'conversations'}, newest first`}</T> : null}
            </View>
          </View>
        )} />
      <StatusScrim />
      <Dock active="mail" hidden={hidden} />
    </View>
  );
}

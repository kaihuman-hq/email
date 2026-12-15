// Select (a check-box glyph) for the glass pill of the top action space; the caller hides it while
// selecting or on an empty list.
import { IconButton } from '../ui/Bar';

export function SelectButton({ onPress }: { onPress: () => void }) {
  return <IconButton icon="checkbox" label="Select" onPress={onPress} />;
}

// Light / dark palette for M2's screens (follows the system scheme). M1's theme hook can replace it.
import { useColorScheme } from 'react-native';
import { dark, light, type Palette } from '../theme/tokens';

export function usePalette(): Palette {
  return useColorScheme() === 'dark' ? dark : light;
}

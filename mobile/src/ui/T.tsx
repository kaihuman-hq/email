// Text in the theme's type scale and palette: <T v="row1" c="mut">.
import { Text, type TextProps, type TextStyle } from 'react-native';
import { useTheme, type Palette } from '../theme';
import type { TypeName } from '../theme/type';

export interface TProps extends TextProps {
  v?: TypeName;
  c?: keyof Palette;
  weight?: 'regular' | 'medium' | 'semi';
  center?: boolean;
}

const SANS = { regular: 'Inter_400Regular', medium: 'Inter_500Medium', semi: 'Inter_600SemiBold' } as const;

export function T({ v = 'body', c = 'fg', weight, center, style, ...rest }: TProps) {
  const th = useTheme();
  const s: TextStyle = {
    ...th.t[v], color: th.c[c],
    ...(weight ? { fontFamily: SANS[weight] } : null),
    ...(center ? { textAlign: 'center' as const } : null),
  };
  return <Text {...rest} style={[s, style]} />;
}

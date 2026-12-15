// Motion: gentle springs; Reduce Motion = fades only. Nothing loops or pulses.
import { Platform } from 'react-native';
import {
  FadeIn, FadeOut, FadeInDown, LinearTransition, ReduceMotion, type WithSpringConfig,
} from 'react-native-reanimated';

export const spring: WithSpringConfig = { damping: 24, stiffness: 240, mass: 1 };
export const softSpring: WithSpringConfig = { damping: 28, stiffness: 160, mass: 1 };

/** A row leaving: 180 ms. */
export function rowExit(_reduced: boolean) {
  return FadeOut.duration(180);
}

/** The list closing the gap (a fade-free layout move; skipped under Reduce Motion).
 * Web: none. Reanimated's web layout transitions read a scroll as a layout move and fight it. */
export function listLayout(reduced: boolean) {
  if (Platform.OS === 'web') return undefined;
  return reduced
    ? LinearTransition.duration(0)
    : LinearTransition.springify().damping(26).stiffness(260).reduceMotion(ReduceMotion.System);
}

/** A card / block entering: rise 8 pt + fade; under Reduce Motion a plain fade. */
export function enter(reduced: boolean, index = 0) {
  const delay = Math.min(index, 6) * 45;
  if (reduced || Platform.OS === 'web') return FadeIn.duration(220).delay(delay);
  return FadeInDown.springify().damping(26).stiffness(180).delay(delay)
    .withInitialValues({ opacity: 0, transform: [{ translateY: 10 }] });
}

export function fadeIn(ms = 200) {
  return FadeIn.duration(ms);
}

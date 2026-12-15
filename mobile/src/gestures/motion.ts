// Motion language (R2 3.1): springs, calm, nothing loops. Reduce Motion = fades only.
import { Easing, useReducedMotion, type WithSpringConfig, type WithTimingConfig } from 'react-native-reanimated';

/** Row / card follows and settles: soft, no visible overshoot. */
export const settle: WithSpringConfig = { damping: 26, stiffness: 260, mass: 1 };
/** Things that leave (row out, card away): quick, decisive. */
export const leave: WithSpringConfig = { damping: 30, stiffness: 320, mass: 0.9, overshootClamping: true };
/** Sheets and pills rising. */
export const rise: WithSpringConfig = { damping: 24, stiffness: 220, mass: 1 };
/** The 180 ms row leave and gap close. */
export const ROW_LEAVE_MS = 180;
export const fade: WithTimingConfig = { duration: 180, easing: Easing.out(Easing.quad) };

export { useReducedMotion };

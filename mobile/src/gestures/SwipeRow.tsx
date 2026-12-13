// Row swipe (R2 3.4): right = Done, left = Later. The row follows the finger (with resistance past
// the commit point), the paper under it turns accent (check) or warm (clock) as it goes, one
// `selection` tick per side, `impact` on commit. Right: slide out, close the gap (180 ms), onDone.
// Left: park at PARK_X, onLater; `parked` false springs it back. Stacks have no Later: a left
// commit springs back. Reduce Motion: fades, no slide (a parked row dims to half instead).
import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import type React from 'react';
import { Platform, StyleSheet, View, type AccessibilityActionEvent, type LayoutChangeEvent } from 'react-native';
import { GestureDetector, usePanGesture, type PanGestureConfig } from 'react-native-gesture-handler';
import Animated, { interpolateColor, useAnimatedStyle, useSharedValue, withSpring, withTiming } from 'react-native-reanimated';
import { scheduleOnRN } from 'react-native-worklets';
import type { Item } from '../api/types';
import { haptics } from '../actions/haptics';
import { usePalette } from '../actions/palette';
import { LOCK_PX, PARK_X, armed, decide, progress, resist, tickDue } from './swipe-core.ts';
import { ROW_LEAVE_MS, fade, leave, settle, useReducedMotion } from './motion';
import { Check, Clock } from './Glyphs';
import { laterStateOf, useLaterHosted, useLaterState } from '../sheets/later-store';

export interface SwipeRowProps {
  item: Item;
  onDone: () => void;
  onLater: () => void;
  children: ReactNode;
  /** Label of the right action (e.g. "Back" in the Done view). */
  doneLabel?: string;
  /** Controlled park: true while the Later sheet is open; false springs the row back. */
  parked?: boolean;
  /** A full pane (Clear's reader): fills its parent and does not close the gap after Done. */
  pane?: boolean;
  /** Paper colour of the row / pane (default: the page background). */
  surface?: string;
  /** Corner radius of the pane (Clear's sheet); the colour underneath is clipped to it. */
  radius?: number;
}

export function SwipeRow({ item, onDone, onLater, children, doneLabel = 'Done', parked, pane = false, surface, radius }: SwipeRowProps) {
  const collapse = !pane;
  const pal = usePalette();
  const reduce = useReducedMotion();
  const x = useSharedValue(0);
  const width = useSharedValue(0);
  const rowH = useSharedValue(0);
  const gap = useSharedValue(0); // 0 = full height, 1 = closed
  const op = useSharedValue(1);
  const leaving = useSharedValue(false);
  const lastArmed = useSharedValue<-1 | 0 | 1>(0);
  const ticked = useSharedValue(0); // bit 1 right, bit 2 left: one tick per side per gesture
  const backTimer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);

  // A different item starts fresh (keyed by identity: a re-render with a new object must not
  // snap a leaving row back; a row put back after undo / failure mounts anew).
  const itemKey = item.t === 'thread' ? `t:${item.id}` : `s:${item.key}`;
  useEffect(() => {
    leaving.value = false; gap.value = 0; op.value = 1; x.value = 0;
  }, [itemKey, leaving, gap, op, x]);

  useEffect(() => () => clearTimeout(backTimer.current), []);

  const springBack = useCallback(() => {
    clearTimeout(backTimer.current);
    if (reduce) { x.value = withTiming(0, fade); op.value = withTiming(1, fade); }
    else x.value = withSpring(0, settle);
  }, [op, reduce, x]);

  useEffect(() => { if (parked === false) springBack(); }, [parked, springBack]);

  // With a <LaterHost/> mounted and no `parked` prop, the shared sheet drives the park:
  // closed without a choice = spring back; a choice = the row leaves to the left.
  const hosted = useLaterHosted();
  const sheet = useLaterState(itemKey);
  const wasOpen = useRef(false);
  useEffect(() => {
    if (parked !== undefined || !hosted) return;
    if (sheet === 'open') { wasOpen.current = true; return; }
    if (!wasOpen.current) return;
    wasOpen.current = false;
    if (sheet === 'idle') { springBack(); return; }
    leaving.value = true;
    const close = () => { 'worklet'; if (collapse) gap.value = withTiming(1, { duration: ROW_LEAVE_MS }); };
    if (reduce) op.value = withTiming(0, fade, (d) => { 'worklet'; if (d) close(); });
    else x.value = withSpring(-Math.max(width.value, 320) * 1.05, leave, (d) => { 'worklet'; if (d) close(); });
  }, [sheet, hosted, parked, springBack, collapse, gap, leaving, op, reduce, width, x]);

  const commitRight = useCallback(() => {
    haptics.commit();
    leaving.value = true;
    const close = () => {
      'worklet';
      if (!collapse) { scheduleOnRN(onDone); return; }
      gap.value = withTiming(1, { duration: ROW_LEAVE_MS }, (done) => { 'worklet'; if (done) scheduleOnRN(onDone); });
    };
    if (reduce) op.value = withTiming(0, fade, (done) => { 'worklet'; if (done) close(); });
    else x.value = withSpring(Math.max(width.value, 320) * 1.05, leave, (done) => { 'worklet'; if (done) close(); });
  }, [collapse, gap, leaving, onDone, op, reduce, width, x]);

  const commitLeft = useCallback(() => {
    if (item.t === 'stack') { springBack(); return; } // stacks have no Later
    haptics.commit();
    if (reduce) { x.value = withTiming(0, fade); op.value = withTiming(0.5, fade); } // parked cue, no slide
    else x.value = withSpring(PARK_X, settle);
    onLater();
    clearTimeout(backTimer.current);
    if (parked !== undefined) return;
    // Uncontrolled caller: rest briefly, then come back. Hosted: when the shared sheet did not open
    // for this row (the caller declined to ask), come back too.
    if (!hosted) backTimer.current = setTimeout(springBack, 450);
    else backTimer.current = setTimeout(() => { if (laterStateOf(itemKey) === 'idle') springBack(); }, 400);
  }, [hosted, item.t, itemKey, onLater, op, parked, reduce, springBack, x]);

  // `decide` is plain JS (not a worklet), so the release is judged on the JS thread.
  const release = useCallback((dx: number, vx: number) => {
    const o = decide({ dx, vx: vx / 1000, width: width.value, axis: 'x' });
    if (o === 'right') commitRight();
    else if (o === 'left') commitLeft();
    else springBack();
  }, [commitLeft, commitRight, springBack, width]);

  const tick = useCallback(() => haptics.armed(), []);
  // A drag must not end in a tap on the row (web fires the press on pointer up): children stop
  // taking touches while the pan is active and for a moment after.
  const [dragging, setDragging] = useState(false);
  const dragEnd = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  const draggingRef = useRef(false);
  const startDrag = useCallback(() => { clearTimeout(dragEnd.current); draggingRef.current = true; setDragging(true); }, []);
  const stopDrag = useCallback(() => { clearTimeout(dragEnd.current); dragEnd.current = setTimeout(() => { draggingRef.current = false; setDragging(false); }, 250); }, []);
  useEffect(() => () => clearTimeout(dragEnd.current), []);
  // Web: the browser's click after a mouse drag reaches the row's Pressable (react-native-web
  // presses on `click`), so swallow clicks in the capture phase while a drag is on.
  const hostRef = useRef<React.ComponentRef<typeof View>>(null);
  useEffect(() => {
    if (Platform.OS !== 'web') return;
    const el = hostRef.current as unknown as HTMLElement | null;
    if (!el?.addEventListener) return;
    const stop = (e: Event) => { if (draggingRef.current) { e.stopPropagation(); e.preventDefault(); } };
    el.addEventListener('click', stop, true);
    return () => el.removeEventListener('click', stop, true);
  }, []);

  const pan = usePanGesture(useMemo<PanGestureConfig>(() => ({
    activeOffsetX: [-LOCK_PX, LOCK_PX],
    failOffsetY: [-LOCK_PX, LOCK_PX],
    onActivate: () => { 'worklet'; lastArmed.value = 0; ticked.value = 0; scheduleOnRN(startDrag); },
    onUpdate: (e) => {
      'worklet';
      if (leaving.value) return;
      const w = width.value;
      x.value = resist(e.translationX, w);
      const a = armed(e.translationX, w);
      const bit = a === 1 ? 1 : a === -1 ? 2 : 0;
      if (tickDue(lastArmed.value, a) && (ticked.value & bit) === 0) {
        ticked.value = ticked.value | bit;
        scheduleOnRN(tick);
      }
      lastArmed.value = a;
    },
    onDeactivate: (e) => {
      'worklet';
      scheduleOnRN(stopDrag);
      if (leaving.value) return;
      // Only a gesture that ended (finger up) commits; a cancelled one (system took the touch) springs back.
      if (e.canceled) scheduleOnRN(springBack);
      else scheduleOnRN(release, e.translationX, e.velocityX);
    },
  }), [lastArmed, leaving, release, springBack, startDrag, stopDrag, tick, ticked, width, x]));

  const rowStyle = useAnimatedStyle(() => ({ transform: [{ translateX: x.value }], opacity: op.value }));
  const wrapStyle = useAnimatedStyle(() => (
    leaving.value && collapse && rowH.value > 0 ? { height: rowH.value * (1 - gap.value), opacity: 1 - gap.value } : {}
  ));
  const under = useAnimatedStyle(() => {
    const p = progress(x.value, width.value);
    const to = x.value >= 0 ? pal.acc : pal.warnBg;
    return { backgroundColor: interpolateColor(p, [0, 1], [pal.pane, to]), opacity: x.value === 0 ? 0 : 1 };
  });
  const checkStyle = useAnimatedStyle(() => {
    const p = x.value > 0 ? progress(x.value, width.value) : 0;
    return { opacity: p, transform: [{ scale: 0.6 + 0.4 * p }] };
  });
  const clockStyle = useAnimatedStyle(() => {
    const p = x.value < 0 ? progress(x.value, width.value) : 0;
    return { opacity: p, transform: [{ scale: 0.6 + 0.4 * p }] };
  });

  const onLayout = (e: LayoutChangeEvent) => {
    width.value = e.nativeEvent.layout.width;
    if (!leaving.value) rowH.value = e.nativeEvent.layout.height;
  };

  const onA11y = (e: AccessibilityActionEvent) => {
    if (e.nativeEvent.actionName === 'done') commitRight();
    else if (e.nativeEvent.actionName === 'later') commitLeft();
  };

  return (
    <Animated.View
      style={[s.wrap, pane ? s.flex : null, radius ? { borderRadius: radius } : null, wrapStyle]}
      onLayout={onLayout}
      accessibilityActions={[{ name: 'done', label: doneLabel }, { name: 'later', label: 'Later' }]}
      onAccessibilityAction={onA11y}
    >
      <Animated.View style={[StyleSheet.absoluteFill, s.under, under]} pointerEvents="none">
        <Animated.View style={[s.icon, checkStyle]}><Check color={pal.onAcc} /></Animated.View>
        <View style={s.flex} />
        <Animated.View style={[s.icon, clockStyle]}><Clock color={pal.warn} /></Animated.View>
      </Animated.View>
      <GestureDetector gesture={pan} touchAction="pan-y">
        <Animated.View style={[{ backgroundColor: surface ?? pal.bg }, pane ? s.flex : null, rowStyle]}>
          <View ref={hostRef} style={pane ? s.flex : null} pointerEvents={dragging ? 'none' : 'auto'}
            onMoveShouldSetResponderCapture={() => draggingRef.current} onResponderTerminationRequest={() => false}>{children}</View>
        </Animated.View>
      </GestureDetector>
    </Animated.View>
  );
}

const s = StyleSheet.create({
  wrap: { overflow: 'hidden' },
  under: { flexDirection: 'row', alignItems: 'center', paddingHorizontal: 24 },
  icon: { width: 28, alignItems: 'center' },
  flex: { flex: 1 },
});

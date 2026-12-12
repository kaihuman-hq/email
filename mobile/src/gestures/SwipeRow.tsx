// Pass-through stub; WP-M2 replaces it with the swipe gesture (right = Done, left = Later).
import type { ReactNode } from 'react';
import type { Item } from '../api/types';

export interface SwipeRowProps { item: Item; onDone: () => void; onLater: () => void; children: ReactNode }

export function SwipeRow({ children }: SwipeRowProps) {
  return <>{children}</>;
}

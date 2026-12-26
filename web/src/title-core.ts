/** Window title with the unread count in front ("(3) Feed · mail"). */
export const badgeTitle = (base: string, n: number): string => (n > 0 ? `(${n > 99 ? '99+' : n}) ${base}` : base);

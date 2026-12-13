// Sender tile: kept for older call sites; the real thing is <Avatar> (brand monogram or initials).
import type { Tile as TileData } from '../api/types';
import { Avatar } from './Avatar';

export function Tile({ tile, size = 40, addr, name }: { tile?: TileData; size?: number; addr?: string; name?: string }) {
  return <Avatar tile={tile} size={size} addr={addr} name={name} />;
}

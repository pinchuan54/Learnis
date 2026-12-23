import type { Layer, Skin } from './format';

const files = import.meta.glob<Skin>('../../skins/*.json', { eager: true, import: 'default' });

/** skins/ 里的每一个，按文件名取 */
export const SKINS = Object.fromEntries(
  Object.entries(files).map(([path, skin]) => [path.replace(/^.*\/|\.json$/g, ''), skin]),
);

/** 有没有哪一层是 test 说的这种 */
export function some(skin: Skin, test: (layer: Layer) => unknown): boolean {
  const look = (layer: Layer): boolean => Boolean(test(layer)) || (layer.children ?? []).some(look);
  return [skin.root, ...Object.values(skin.parts ?? {})].some(look);
}

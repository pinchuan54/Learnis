import type { Skin } from './format';

const files = import.meta.glob<Skin>('../../skins/*.json', { eager: true, import: 'default' });

/** skins/ 里的每一个，按文件名取 */
export const SKINS = Object.fromEntries(
  Object.entries(files).map(([path, skin]) => [path.replace(/^.*\/|\.json$/g, ''), skin]),
);

import type { Layer, OptionValue, Skin } from './format';

const files = import.meta.glob<Skin>('../../skins/*.json', { eager: true, import: 'default' });

/** skins/ 里的每一个，按文件名取 */
export const SKINS = Object.fromEntries(
  Object.entries(files).map(([path, skin]) => [path.replace(/^.*\/|\.json$/g, ''), skin]),
);

/** 主窗口、悬浮窗各能用哪些皮肤，按该列出来的顺序 */
export const skinsFor = (place: 'main' | 'float') =>
  Object.entries(SKINS)
    .filter(([, skin]) => skin[place])
    .sort(([, a], [, b]) => (a.order ?? 255) - (b.order ?? 255))
    .map(([value, { name }]) => ({ value, label: name }));

/** 设置里选的皮肤；没有这个了、或者不能用在这里，就用第一个 */
export const chosenSkin = (place: 'main' | 'float', name: string) =>
  SKINS[name]?.[place] ? name : skinsFor(place)[0].value;

/** 选项现在各是什么：saved 里存过、又认得的用存的，其余用默认的 */
export const optionsOf = ({ options = {} }: Skin, saved: Record<string, OptionValue>) =>
  Object.fromEntries(
    Object.entries(options).map(([key, { choices, default: normal }]) => {
      const value = saved[key];
      const known = choices ? choices.some(([one]) => one === value) : typeof value === 'boolean';
      return [key, known ? value : normal];
    }),
  );

/** 有没有哪一层是 test 说的这种 */
export function some(skin: Skin, test: (layer: Layer) => unknown): boolean {
  const look = (layer: Layer): boolean => Boolean(test(layer)) || (layer.children ?? []).some(look);
  return [skin.root, ...Object.values(skin.parts ?? {})].some(look);
}

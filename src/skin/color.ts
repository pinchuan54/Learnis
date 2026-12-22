/** 各分量 0 ~ 1，sRGB */
export type Rgb = [r: number, g: number, b: number];

export const rgb = (hex: string) =>
  [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255) as Rgb;

/**
 * `accent 20% on bg` 一类的写法 → CSS 颜色；name 查颜色名，查到的可以是另一条写法。
 * 颜色本身带着不透明度时，再写百分比是在它上面打折
 */
export function css(expr: string, name: (key: string) => string): string {
  const [front, back] = expr.split(' on ');
  const [key, percent = '100%'] = front.split(' ');
  if (!key.startsWith('#')) {
    const known = name(key);
    if (known.includes(' on ')) return css(known, name);
    const [hex, own = '100%'] = known.split(' ');
    const k = (parseFloat(own) * parseFloat(percent)) / 100;
    return css(`${hex} ${k}%${back ? ` on ${back}` : ''}`, name);
  }
  const [c, k] = [rgb(key), parseFloat(percent) / 100];
  if (!back) return `rgb(${c.map((v) => Math.round(v * 255)).join(' ')} / ${k})`;
  const base = rgb(back.startsWith('#') ? back : name(back));
  return `color(srgb ${c.map((v, i) => v * k + base[i] * (1 - k)).join(' ')})`;
}

import { describe, expect, it } from 'vitest';
import readme from '../../skins/README.md?raw';
import { css } from './color';
import { Flow } from './flow';
import type { Layer, Reading, Skin } from './format';
import { expand, facts, holds, keyframes, resolve, sample, turn, type State } from './model';

/** skins/ 里的每一个，加上说明里的例子 */
const SKINS = {
  ...import.meta.glob<Skin>('../../skins/*.json', { eager: true, import: 'default' }),
  说明里的例子: JSON.parse(/```json\n(\{.+?\n\})\n```/s.exec(readme)![1]) as Skin,
};

const reading: Reading = {
  texts: { clock: '1:36:54', hm: '1:36', hh: '01', h: '1', mm: '36', ss: '54', sign: '' },
  studied: 4986,
  seconds: 5814,
  heading: -1,
  dir: -1,
  progress: 0.46,
  state: { running: true, over: false, drain: true, under: false, level: 0 },
  colors: { plan: '#0a84ff', accent: '#0a84ff', under: '#0a84ff' },
};

describe('条件', () => {
  const state: State = { running: true, over: false, level: 2, flow: 'ruler', h: true };
  it.each([
    ['running', true],
    ['!running', false],
    ['running&!over', true],
    ['over|h', true],
    ['over|!h', false],
    ['level=2', true],
    ['!level=2', false],
    ['flow=ruler&running', true],
    ['flow=pulse', false],
  ])('%s → %s', (condition, yes) => expect(holds(condition, state)).toBe(yes));

  it('名字写错了要报错，不能悄悄当成不成立', () => {
    expect(() => holds('runing', state)).toThrow('runing');
  });
});

describe('叠出这一刻的样子', () => {
  const skin = {
    timings: { look: [0.3], move: [0.5], quick: [0.1] },
    parts: { dot: { fill: 'fg', opacity: 0.5, when: [{ if: 'over', set: { fill: 'accent' } }] } },
    root: {},
  } as unknown as Skin;
  const layer = expand(skin, {
    use: 'dot',
    width: 4,
    when: [{ if: 'open', set: { width: 8, opacity: 1 }, with: { opacity: 'quick' } }],
  } as Layer);

  it('部件自己的条件在前，用它的地方写的在后', () => {
    const { look } = resolve(skin, layer, { over: true, open: true });
    expect(look).toMatchObject({ fill: 'accent', width: 8, opacity: 1 });
  });
  it('条件不成立就还原', () => {
    const { look } = resolve(skin, layer, { over: false, open: false });
    expect(look).toMatchObject({ fill: 'fg', width: 4, opacity: 0.5 });
  });
  it('大小用 move，颜色和透明度用 look，写明了的用写明的', () => {
    const { timing } = resolve(skin, layer, { over: false, open: true });
    expect([timing('width'), timing('fill'), timing('opacity')]).toEqual([[0.5], [0.3], [0.1]]);
  });
});

describe('会动的值', () => {
  it('没写位置的均分，两个值之间匀速', () => {
    expect(keyframes({ by: 'progress', keys: [0, 10, 40] })).toEqual([
      [0, 0],
      [0.5, 10],
      [1, 40],
    ]);
    expect(sample({ by: 'progress', keys: [0, 10, 40] }, 0.75)).toBe(25);
    expect(sample({ by: 'progress', keys: ['100%', '0%'] }, 0.25)).toBe('75%');
  });
  it('跟着表上的数走', () => {
    expect(turn('minute', reading)).toBeCloseTo(54 / 60);
    expect(turn('hour', reading)).toBeCloseTo((36 * 60 + 54) / 3600);
    expect(turn('progress', reading)).toBe(0.46);
  });
});

describe('颜色', () => {
  const names: Record<string, string> = {
    fg: '#ffffff',
    bg: '#000000',
    dim: '#ffffff 50%',
    mix: 'fg 20% on bg',
  };
  it.each([
    ['fg', 'rgb(255 255 255 / 1)'],
    ['fg 20%', 'rgb(255 255 255 / 0.2)'],
    ['dim 50%', 'rgb(255 255 255 / 0.25)'],
    ['mix', 'color(srgb 0.2 0.2 0.2)'],
    ['#ff0000 50% on bg', 'color(srgb 0.5 0 0)'],
  ])('%s → %s', (expr, result) => expect(css(expr, (name) => names[name])).toBe(result));
});

describe('循环动画的钟', () => {
  it('暂停后再走 0.225 秒的路程就停住', () => {
    const flow = new Flow();
    flow.jump(100, true, 0);
    expect(flow.seconds(5)).toBe(105);
    flow.run(false, 5);
    expect(flow.rate(5)).toBe(1);
    expect(flow.seconds(5.45)).toBeCloseTo(105.225);
    expect(flow.rate(9)).toBe(0);
    expect(flow.seconds(9)).toBeCloseTo(105.225);
  });
});

/** 每个皮肤在每种状态下都能算出来：名字、颜色、快慢没写错 */
describe.each(Object.entries(SKINS))('皮肤 %s', (_, skin) => {
  const options = Object.entries(skin.options ?? {}).map(([key, o]) => ({
    key,
    values: o.choices?.map(([value]) => value) ?? [true, false],
  }));
  const base = { open: false, pressed: false, grab: '', ...facts(reading) };
  const states: State[] = [
    base,
    ...['open', 'pressed', 'running', 'over', 'drain', 'under', 'h', 'sign'].map((key) => ({
      ...base,
      [key]: !base[key as keyof typeof base],
    })),
  ].flatMap((state) =>
    options.reduce<State[]>(
      (all, { key, values }) => all.flatMap((s) => values.map((v) => ({ ...s, [key]: v }))),
      [state],
    ),
  );
  const name = (key: string): string => {
    if (key in reading.colors) return '#0a84ff';
    const value = skin.colors[key];
    if (!value) throw new Error(`没有这个颜色：${key}`);
    return typeof value === 'string' ? value : value.dark;
  };
  const visit = (layer: Layer, state: State) => {
    if (layer.if) holds(layer.if, state);
    const { look, timing } = resolve(skin, layer, state);
    for (const key of Object.keys(look)) timing(key as keyof typeof look);
    const { fill, stroke, ink } = look;
    const stops =
      typeof fill === 'object' ? fill.stops.map((s) => (typeof s === 'string' ? s : s[1])) : [fill];
    for (const c of [...stops, stroke, ink]) if (c && !c.startsWith('ink')) css(c, name);
    if (look.shadow) expect(skin.shadows).toHaveProperty(look.shadow);
    for (const child of layer.children ?? []) visit(child, state);
  };
  it('写明了能用在哪，选项的默认值能选', () => {
    expect(skin.main ?? skin.float).toBeTruthy();
    for (const { key, values } of options) expect(values).toContain(skin.options![key].default);
  });
  it(`${states.length} 种状态`, () => {
    const root = expand(skin, skin.root);
    for (const state of states) visit(root, state);
  });
});

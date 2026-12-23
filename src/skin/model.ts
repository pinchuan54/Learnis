/** 皮肤数据的纯计算：展开 use、判断条件、按状态叠出这一刻的样子。不碰页面，原生播放器有一份一样的 */
import type {
  Condition,
  Eased,
  Layer,
  Look,
  Num,
  Reading,
  Skin,
  Timing,
  Themed,
  Value,
} from './format';

export type Theme = 'light' | 'dark';
/** 条件里能用的名字和现在的值 */
export type State = Record<string, boolean | number | string>;

/** 展开 use，之后就只有图层了 */
export function expand(skin: Skin, layer: Layer): Layer {
  const { use, ...own } = layer;
  if (use && !skin.parts?.[use]) throw new Error(`没有这个部件：${use}`);
  const base = use ? expand(skin, skin.parts![use]) : {};
  const { children = [], ...rest } = { ...base, ...own };
  return {
    ...rest,
    when: [...(base.when ?? []), ...(own.when ?? [])],
    ease: { ...base.ease, ...own.ease },
    children: children.map((child) => expand(skin, child)),
  };
}

/** 软件给的状态、读数里哪些字不是空的 */
export const facts = ({ state, texts }: Reading): State => ({
  ...state,
  ...Object.fromEntries(Object.entries(texts).map(([name, text]) => [name, text !== ''])),
});

export function holds(condition: Condition, state: State): boolean {
  const term = (text: string) => {
    const [name, value] = text.replace('!', '').split('=');
    if (!(name in state)) throw new Error(`条件里有不认识的名字：${name}`);
    const yes = value === undefined ? Boolean(state[name]) : String(state[name]) === value;
    return yes !== text.startsWith('!');
  };
  return condition.split('|').some((all) => all.split('&').every(term));
}

/** 位置、大小、变形默认用 move，其余（颜色、透明度、投影）用 look */
const MOVES = new Set<string>(
  'left right top bottom width height gap pad after radius path box thick trim x y scale scaleX rotate'.split(
    ' ',
  ),
);

/** 这一刻的样子，和每一项变过来用哪种过渡 */
export function resolve(skin: Skin, layer: Layer, state: State) {
  // when 里设过、底子上没写的项也要在，值是 undefined：条件不成立时要还原，不能停在上一次的样子
  const touched = (layer.when ?? []).flatMap((rule) => Object.keys(rule.set));
  const look: Look = { ...Object.fromEntries(touched.map((key) => [key, undefined])), ...layer };
  const named: Record<string, string> = { ...layer.ease };
  for (const rule of layer.when ?? []) {
    if (!holds(rule.if, state)) continue;
    Object.assign(look, rule.set);
    for (const key of Object.keys(rule.set) as Eased[]) {
      const name = rule.with?.[key] ?? layer.ease?.[key];
      if (name) named[key] = name;
      else delete named[key];
    }
  }
  const timing = (key: keyof Look): Timing => {
    const name = named[key] ?? (MOVES.has(key) ? 'move' : 'look');
    const found = skin.timings[name];
    if (!found) throw new Error(`没有这种快慢：${name}`);
    return found;
  };
  return { look, timing, /** 皮肤写明了这一项的过渡 */ eased: (key: keyof Look) => key in named };
}

export const themed = <T>(value: Themed<T>, theme: Theme): T =>
  value !== null && typeof value === 'object' && theme in value
    ? (value as { light: T; dark: T })[theme]
    : (value as T);

/* ---------- 会动的值 ---------- */

/** 没写位置的均分 */
export function keyframes(value: Exclude<Value, Num>): [at: number, Num][] {
  const keys = ('keys' in value && value.keys) || [0, 1];
  return keys.map((key, i) => (Array.isArray(key) ? key : [i / (keys.length - 1), key]));
}

/** 走到 phase（0 ~ 1）时的值，两个值之间匀速 */
export function sample(value: Exclude<Value, Num>, phase: number): Num {
  const keys = keyframes(value);
  const next = Math.max(
    1,
    keys.findIndex(([at]) => at >= phase),
  );
  const [[from, a], [to, b]] = [keys[next - 1], keys[next]];
  const k = to > from ? (phase - from) / (to - from) : 1;
  const mixed = parseFloat(String(a)) + (parseFloat(String(b)) - parseFloat(String(a))) * k;
  return String(a).endsWith('%') || String(b).endsWith('%') ? `${mixed}%` : mixed;
}

/** 取小数部分，负数也从下往上数 */
export const fraction = (v: number) => ((v % 1) + 1) % 1;

/** 走一圈多少秒 */
export const PERIOD = { minute: 60, hour: 3600, halfday: 43200 };
export type Period = keyof typeof PERIOD;
/** 现在是几成：跟着进度的就是进度，跟着表上的数的看它在这一圈里走到哪 */
export const turn = (by: Period | 'progress', { seconds, progress }: Reading) =>
  by === 'progress' ? progress : fraction(seconds / PERIOD[by]);

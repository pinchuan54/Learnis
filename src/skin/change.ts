/** 换字的动作：旧画面、新画面各摆一份，按 Change.parts 走一遍 */
import type { Change, ChangePart, Curve, Num } from './format';

export const curve = (c: Curve = 'linear') =>
  Array.isArray(c) ? `cubic-bezier(${c})` : c === 'inOut' ? 'ease-in-out' : c;

const div = (css: string, ...children: Node[]) => {
  const el = document.createElement('div');
  el.style.cssText = css;
  el.append(...children);
  return el;
};

/** part 走到自己那一段的 p（0 ~ 1）时的样子。mirror 为 -1 时上下镜像；100% 是 full 那么长 */
function pose(part: ChangePart, p: number, mirror: 1 | -1, full = '100%'): Keyframe {
  const mix = <T>([a, b]: [T, T], css: (v: T) => string) =>
    `calc(${css(a)} * ${1 - p} + ${css(b)} * ${p})`;
  const { y, turn, opacity, shade } = part;
  const far = (v: Num) =>
    typeof v === 'number' ? `${mirror * v}px` : `${(mirror * parseFloat(v)) / 100} * ${full}`;
  const moves = [
    y && `translateY(${mix(y, far)})`,
    turn && `rotateX(${mix(turn, (v) => `${mirror * v}deg`)})`,
  ];
  return {
    transform: moves.filter(Boolean).join(' ') || 'none',
    ...(opacity && { opacity: mix(opacity, String) }),
    ...(shade && { filter: `brightness(${mix(shade, (v) => String(1 - v))})` }),
  };
}

const COVER = 'position:absolute;inset:0;';

/** 在 host 里给 change.parts 各摆一层旧画面或新画面，都先藏着；rest 是原来那一层，也藏起来 */
function stand(
  host: HTMLElement,
  rest: HTMLElement,
  change: Change,
  picture: (which: 'old' | 'new') => HTMLElement,
  dir: 1 | -1,
) {
  host.querySelector(':scope > .stage')?.remove();
  const stage = div(COVER + (change.perspective ? `perspective:${change.perspective}px` : ''));
  stage.className = 'stage';
  for (const part of change.parts) {
    const image = picture(part.show);
    let el = div(COVER, image);
    if (part.half) {
      const top = (part.half === 'top') === dir > 0;
      const [near, far] = top ? ['top', 'bottom'] : ['bottom', 'top'];
      image.style.cssText += `;position:absolute;left:0;right:0;height:200%;${near}:0;visibility:inherit`;
      el = div(
        `position:absolute;left:0;right:0;height:50%;${near}:0;overflow:hidden;transform-origin:${far};backface-visibility:hidden`,
        image,
      );
    }
    el.style.visibility = 'hidden';
    stage.append(el);
  }
  host.append(stage);
  rest.style.visibility = 'hidden';
  if (change.fade) {
    const [a, b] = [change.fade * 100, 100 - change.fade * 100];
    host.style.maskImage = `linear-gradient(to bottom, transparent 0, #000 ${a}%, #000 ${b}%, transparent 100%)`;
  }
  return stage;
}

/**
 * 在 host 里播一遍换字，播完只留下 rest：原来那一层，已经是新字。
 * picture 给出旧画面或新画面的一份拷贝
 */
export function play(
  host: HTMLElement,
  rest: HTMLElement,
  change: Change,
  picture: (which: 'old' | 'new') => HTMLElement,
  dir: 1 | -1,
) {
  const stage = stand(host, rest, change, picture, dir);
  const played = change.parts.map((part, i) => {
    const [from, to] = part.time;
    const frames = [0, 1].map((p) => ({ visibility: 'visible', ...pose(part, p, dir) }));
    const [delay, duration] = [from * 1000, (to - from) * 1000];
    return stage.children[i].animate(frames, { delay, duration, easing: curve(part.ease) });
  });
  const last = played.reduce((a, b) =>
    (b.effect!.getComputedTiming().endTime as number) >
    (a.effect!.getComputedTiming().endTime as number)
      ? b
      : a,
  );
  last.onfinish = () => {
    // 没播完又换了一次的，由后来的那次收尾
    if (!stage.isConnected) return;
    stage.remove();
    host.style.maskImage = '';
    if (change.rest !== false) rest.style.visibility = '';
  };
}

/** 位数变了，格子的宽度这样伸缩 */
const GROW = { duration: 420, easing: 'cubic-bezier(0.22, 1, 0.36, 1)' };

/** 一位数滚到哪：现在的字、下一个字、滚了几成。写了好几个的是接下来每 SAMPLE_MS 毫秒一个，由浏览器播 */
export type Rolling = [now: string, next: string, at: number[]];
export const SAMPLE_MS = 16;

/** 一格：停着时的字；由软件掌着时，正滚的是哪两个字、摆着它们的 stage、各层的动画 */
interface Slot {
  el: HTMLElement;
  char: string;
  pair: string;
  stage?: HTMLElement;
  runs: Animation[];
}

/** 一排格子，每格一个字，各自换各自的 */
export class Chars {
  private readonly slots: Slot[] = [];
  private readonly el: HTMLElement;
  private readonly change: Change;
  private readonly line: number;
  private readonly lift: Record<string, number>;

  constructor(el: HTMLElement, change: Change, line: number, lift: Record<string, number>) {
    [this.el, this.change, this.line, this.lift] = [el, change, line, lift];
  }

  private glyph(ch: string) {
    return Object.assign(div(`transform:translateY(${-(this.lift[ch] ?? 0)}em)`), {
      textContent: ch,
    });
  }

  private grow(el: HTMLElement, out: boolean) {
    const frames = [
      { width: '0px', opacity: 0 },
      { width: `${el.offsetWidth}px`, opacity: 1 },
    ];
    return el.animate(out ? frames.reverse() : frames, GROW);
  }

  /** 格子的个数对上字数，多了少了都在左边 */
  private fit(count: number, animate: boolean) {
    const { slots } = this;
    while (slots.length > count) {
      const { el } = slots.shift()!;
      if (animate) this.grow(el, true).onfinish = () => el.remove();
      else el.remove();
    }
    while (slots.length < count) {
      const el = div(`position:relative;overflow:hidden;height:${this.line}em`);
      this.el.prepend(el);
      slots.unshift({ el, char: '', pair: '', runs: [] });
    }
  }

  private put(slot: Slot, char: string, pair = '') {
    const rest = this.glyph(char);
    slot.el.replaceChildren(rest);
    slot.el.style.maskImage = '';
    Object.assign(slot, { char, pair, stage: undefined, runs: [] });
    return rest;
  }

  set(text: string, dir: 1 | -1, animate: boolean) {
    this.fit(text.length, animate);
    this.slots.forEach((slot, i) => {
      const [was, now] = [slot.char, text[i]];
      if (was === now && !slot.pair) return;
      const rest = this.put(slot, now);
      if (!animate) return;
      if (was) play(slot.el, rest, this.change, (w) => this.glyph(w === 'old' ? was : now), dir);
      else this.grow(slot.el, false);
    });
  }

  /** 由软件说每一位滚到哪，digits 和 text 里的数字从右往左对 */
  hold(text: string, digits: Rolling[]) {
    this.fit(text.length, false);
    let left = digits.length;
    for (let i = text.length - 1; i >= 0; i--) {
      const slot = this.slots[i];
      const [now, next, at] = (/\d/.test(text[i]) && digits[--left]) || [text[i], '', []];
      const pair = at.some((p) => p > 0) ? now + next : '';
      if (slot.char !== now || slot.pair !== pair) {
        const rest = this.put(slot, now, pair);
        const glyph = (which: 'old' | 'new') => this.glyph(which === 'old' ? now : next);
        if (pair) slot.stage = stand(slot.el, rest, this.change, glyph, 1);
      }
      if (slot.stage) slot.runs = this.roll(slot.stage, slot.runs, at);
    }
  }

  /** 把 stage 的各层摆到第一个位置；还有后面的就由浏览器接着播，播完停在最后。was 是原来的动画 */
  private roll(stage: HTMLElement, was: Animation[], at: number[]) {
    const { parts } = this.change;
    const end = Math.max(...parts.map((part) => part.time[1]));
    for (const run of was) run.cancel();
    return parts.map((part, i) => {
      const [from, to] = part.time;
      const look = (p: number) => {
        const mine = Math.min(1, Math.max(0, (p * end - from) / (to - from)));
        const style = pose(part, mine, 1, `${this.line}em`);
        // 一直看得见的不写 visibility：带上它，浏览器就不肯放到合成线程去播
        if (from === 0 && to === end) return style;
        const seen = p * end >= from && (p * end < to || to === end);
        return { ...style, visibility: seen ? 'visible' : 'hidden' };
      };
      const el = stage.children[i] as HTMLElement;
      el.style.visibility = '';
      const run = el.animate([...at, at.at(-1)!].map(look), {
        duration: at.length * SAMPLE_MS,
        fill: 'forwards',
      });
      // 有后面的现在就开始走，不等下一帧。不动时也用动画而不是写样式，字才不会对齐到整像素、左右一跳
      if (at.length > 1) run.startTime = document.timeline.currentTime;
      else run.pause();
      return run;
    });
  }
}

/** 换字的动作：旧画面、新画面各摆一份，按 Change.parts 播一遍，播完只留下原来那一层 */
import type { Change, ChangePart, Curve } from './format';

export const curve = (c: Curve = 'linear') =>
  Array.isArray(c) ? `cubic-bezier(${c})` : c === 'inOut' ? 'ease-in-out' : c;

const div = (css: string, ...children: Node[]) => {
  const el = document.createElement('div');
  el.style.cssText = css;
  el.append(...children);
  return el;
};

/** 播 part；mirror 为 -1 时上下镜像；held 是跟着手走，不要快慢。只在自己那段时间看得见 */
function act(el: HTMLElement, part: ChangePart, mirror: 1 | -1, held: boolean) {
  const frame = (i: 0 | 1): Keyframe => ({
    visibility: 'visible',
    transform:
      [
        part.y &&
          `translateY(${mirror * parseFloat(String(part.y[i]))}${typeof part.y[i] === 'number' ? 'px' : '%'})`,
        part.turn && `rotateX(${mirror * part.turn[i]}deg)`,
      ]
        .filter(Boolean)
        .join(' ') || 'none',
    ...(part.opacity && { opacity: part.opacity[i] }),
    ...(part.shade && { filter: `brightness(${1 - part.shade[i]})` }),
  });
  const [from, to] = part.time;
  return el.animate([frame(0), frame(1)], {
    delay: from * 1000,
    duration: (to - from) * 1000,
    easing: held ? 'linear' : curve(part.ease),
  });
}

const COVER = 'position:absolute;inset:0;';

/**
 * 在 host 里播一遍换字。rest 是原来那一层（已经是新字），播的时候藏起来；
 * picture 给出旧画面或新画面的一份拷贝。held 是摆好了先不播，由外面说走到哪
 */
export function play(
  host: HTMLElement,
  rest: HTMLElement,
  change: Change,
  picture: (which: 'old' | 'new') => HTMLElement,
  dir: 1 | -1,
  held = false,
) {
  host.querySelector(':scope > .stage')?.remove();
  const stage = div(COVER + (change.perspective ? `perspective:${change.perspective}px` : ''));
  stage.className = 'stage';
  const played = change.parts.map((part) => {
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
    return act(el, part, dir, held);
  });
  host.append(stage);
  rest.style.visibility = 'hidden';
  if (change.fade) {
    const [a, b] = [change.fade * 100, 100 - change.fade * 100];
    host.style.maskImage = `linear-gradient(to bottom, transparent 0, #000 ${a}%, #000 ${b}%, transparent 100%)`;
  }
  const last = played.reduce((a, b) =>
    (b.effect!.getComputedTiming().endTime as number) >
    (a.effect!.getComputedTiming().endTime as number)
      ? b
      : a,
  );
  last.onfinish = () => {
    stage.remove();
    host.style.maskImage = '';
    if (change.rest !== false) rest.style.visibility = '';
  };
  if (held) for (const run of played) run.pause();
  return played;
}

/** 位数变了，格子的宽度这样伸缩 */
const GROW = { duration: 420, easing: 'cubic-bezier(0.22, 1, 0.36, 1)' };

/** 一位数滚到哪：现在的字、下一个字、滚了几成 */
export type Rolling = [now: string, next: string, at: number];

/** 一格：停着时的字；由软件掌着时，正滚的是哪两个字、它们的动画 */
interface Slot {
  el: HTMLElement;
  char: string;
  pair: string;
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
    Object.assign(slot, { char, pair, runs: [] });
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

  /** 由软件逐帧说每一位滚到哪，digits 和 text 里的数字从右往左对 */
  hold(text: string, digits: Rolling[]) {
    this.fit(text.length, false);
    const length = Math.max(...this.change.parts.map((part) => part.time[1])) * 1000;
    let left = digits.length;
    for (let i = text.length - 1; i >= 0; i--) {
      const slot = this.slots[i];
      const [now, next, at] = (/\d/.test(text[i]) && digits[--left]) || [text[i], '', 0];
      const pair = at > 0 ? now + next : '';
      if (slot.char !== now || slot.pair !== pair) {
        const rest = this.put(slot, now, pair);
        const glyph = (which: 'old' | 'new') => this.glyph(which === 'old' ? now : next);
        if (pair) slot.runs = play(slot.el, rest, this.change, glyph, 1, true);
      }
      for (const run of slot.runs) run.currentTime = at * length;
    }
  }
}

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

/** 播 part；mirror 为 -1 时上下镜像。只在自己那段时间看得见 */
function act(el: HTMLElement, part: ChangePart, mirror: 1 | -1) {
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
    easing: curve(part.ease),
  });
}

const COVER = 'position:absolute;inset:0;';

/**
 * 在 host 里播一遍换字。rest 是原来那一层（已经是新字），播的时候藏起来；
 * picture 给出旧画面或新画面的一份拷贝
 */
export function play(
  host: HTMLElement,
  rest: HTMLElement,
  change: Change,
  picture: (which: 'old' | 'new') => HTMLElement,
  dir: 1 | -1,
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
    return act(el, part, dir);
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
}

/** 位数变了，格子的宽度这样伸缩 */
const GROW = { duration: 420, easing: 'cubic-bezier(0.22, 1, 0.36, 1)' };

/** 一排格子，每格一个字，各自换各自的 */
export class Chars {
  private slots: HTMLElement[] = [];
  private text = '';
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

  set(text: string, dir: 1 | -1, animate: boolean) {
    if (text === this.text) return;
    const { slots, text: old } = this;
    const grow = (slot: HTMLElement, out: boolean) => {
      const frames = [
        { width: '0px', opacity: 0 },
        { width: `${slot.offsetWidth}px`, opacity: 1 },
      ];
      return slot.animate(out ? frames.reverse() : frames, GROW);
    };
    while (slots.length > text.length) {
      const slot = slots.shift()!;
      if (animate) grow(slot, true).onfinish = () => slot.remove();
      else slot.remove();
    }
    const fresh = text.length - slots.length;
    for (let i = 0; i < fresh; i++) {
      const slot = div(`position:relative;overflow:hidden;height:${this.line}em`);
      this.el.prepend(slot);
      slots.unshift(slot);
    }
    const shift = text.length - old.length;
    slots.forEach((slot, i) => {
      const [was, now] = [i < fresh ? '' : old[i - shift], text[i]];
      if (was === now) return;
      const rest = this.glyph(now);
      slot.replaceChildren(rest);
      if (!animate) return;
      if (was) play(slot, rest, this.change, (w) => this.glyph(w === 'old' ? was : now), dir);
      else grow(slot, false);
    });
    this.text = text;
  }
}

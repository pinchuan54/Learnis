import { mod } from '../../../lib/math';
import type { Layer, Unit } from '../../../skin/format';
import { PERIOD, type Period } from '../../../skin/model';
import type { DialUnit } from '../feel/preset';
import type { DialController } from './controller';
import { digitalDragSeconds } from './digitalDrag';
import type { Place } from './place';

const UNITS: Record<Unit, { seconds: DialUnit; label: string }> = {
  hour: { seconds: 3600, label: '小时' },
  minute: { seconds: 60, label: '分钟' },
  second: { seconds: 1, label: '秒' },
};
const KEY_STEPS: Record<string, number> = { ArrowUp: 1, ArrowDown: -1, PageUp: 10, PageDown: -10 };

/** 皮肤里能拖的一个部件；会转的写明跟着哪个数转 */
interface Grip {
  el: HTMLElement;
  unit: Unit;
  within?: number;
  by?: Period;
}

/** 从 el 的中心看，鼠标在哪个方向（度，12 点是 0）、离多远（按皮肤里的长度）。el 会转，所以从它的父层量 */
function around(el: HTMLElement, { clientX, clientY }: PointerEvent) {
  const parent = el.offsetParent as HTMLElement;
  const box = parent.getBoundingClientRect();
  const zoom = box.width / parent.offsetWidth;
  const x = (clientX - box.left) / zoom - el.offsetLeft - el.offsetWidth / 2;
  const y = (clientY - box.top) / zoom - el.offsetTop - el.offsetHeight / 2;
  return { angle: (Math.atan2(y, x) * 180) / Math.PI + 90, far: Math.hypot(x, y) };
}
/** 从 b 转到 a 最近转多少度 */
const gap = (a: number, b: number) => mod(a - b + 180, 360) - 180;

/**
 * 皮肤里能拖的部件接上鼠标、滚轮、方向键。会转的在 face 里哪儿按下都行，抓最近的一根绕着转；
 * 不转的要按在它身上，上下拖，也能用滚轮和方向键。owner 是皮肤的名字，place 给出现在各转到哪。
 * 返回的 add 交给播放器的 onGrab
 */
export function listenGrips(
  face: HTMLElement,
  owner: string,
  controller: DialController,
  place: () => Place,
  signal: AbortSignal,
) {
  const grips: Grip[] = [];
  const { preset } = controller.engine;
  let held: { grip: Grip; pointer: PointerEvent } | null = null;

  const pick = (event: PointerEvent) => {
    const flat = grips.find(({ el, by }) => !by && el.contains(event.target as Node));
    if (flat) return flat;
    const { turns } = place();
    const hands = grips
      .filter((grip) => grip.by)
      .map((grip) => {
        const { angle, far } = around(grip.el, event);
        const off = Math.abs(gap(angle, turns[grip.by!] * 360));
        return { grip, off, near: grip.within !== undefined && far <= grip.within };
      });
    const loose = hands.filter(({ grip }) => grip.within === undefined);
    return (hands.find(({ near }) => near) ?? loose.sort((a, b) => a.off - b.off)[0])?.grip;
  };

  const on = <K extends keyof HTMLElementEventMap>(
    el: HTMLElement,
    type: K,
    listener: (event: HTMLElementEventMap[K]) => void,
  ) => el.addEventListener(type, listener, { signal, passive: false });

  on(face, 'pointerdown', (event) => {
    const grip = event.button === 0 && pick(event);
    if (!grip) return;
    event.preventDefault();
    try {
      face.setPointerCapture(event.pointerId);
    } catch {
      // 没有真实指针（如脚本合成的事件）时跳过
    }
    held = { grip, pointer: event };
    controller.grab(owner, grip.unit, UNITS[grip.unit].seconds, Date.now());
  });
  on(face, 'pointermove', (event) => {
    if (!held) return;
    const { grip, pointer } = held;
    const { seconds: unit } = UNITS[grip.unit];
    held.pointer = event;
    if (grip.by) {
      const turned = gap(around(grip.el, event).angle, around(grip.el, pointer).angle);
      // 速度 1 时指针正好跟着鼠标转
      controller.drag((turned / 360) * PERIOD[grip.by] * preset.speed[unit], Date.now());
      return;
    }
    const [dy, ms] = [event.clientY - pointer.clientY, event.timeStamp - pointer.timeStamp];
    // 部件多高，一格数字就多高
    const row = grip.el.getBoundingClientRect().height;
    controller.drag(digitalDragSeconds(dy, ms, row, unit, preset), Date.now());
  });
  for (const type of ['pointerup', 'pointercancel'] as const) {
    on(face, type, () => {
      if (held) controller.release(Date.now());
      held = null;
    });
  }

  return function add({ grab, rotate }: Layer, el: HTMLElement) {
    const { unit, within } = typeof grab === 'object' ? grab : { unit: grab! };
    const by = typeof rotate === 'object' && 'by' in rotate ? (rotate.by as Period) : undefined;
    grips.push({ el, unit, within, by });
    (by ? face : el).style.cursor = 'grab';
    if (by) return;

    const { seconds, label } = UNITS[unit];
    Object.assign(el, { role: 'slider', tabIndex: 0 });
    Object.assign(el, { ariaLabel: `拖动调整${label}`, ariaValueText: label });
    const nudge = (steps: number) => controller.nudge(owner, unit, seconds, steps, Date.now());
    let turned = 0;
    on(el, 'wheel', (event) => {
      event.preventDefault();
      const px = event.deltaY * ([1, 33, 100][event.deltaMode] ?? 1);
      // 鼠标滚轮一格约 100 像素；触控板是很多小步，攒够一整格再走
      turned -= (px / 100) * preset.wheel[seconds];
      while (Math.abs(turned) >= 1) {
        const step = Math.sign(turned);
        turned -= step;
        nudge(step);
      }
    });
    on(el, 'keydown', (event) => {
      const steps = KEY_STEPS[event.key];
      if (!steps) return;
      event.preventDefault();
      nudge(steps);
    });
  };
}

import { useEffect, useEffectEvent, useRef } from 'react';
import { mod } from '../../features/timer/feel/spring';
import styles from './Wheel.module.css';
import { WHEEL_ITEM, WHEEL_RADIUS, WHEEL_STEP, WheelModel } from './wheelModel';

/** 系统设置了「减少动画」时直接到位 */
const reduced = () => window.matchMedia('(prefers-reduced-motion: reduce)').matches;

/** 同时画出的数字个数，中间那个是选中的 */
const SLOTS = 9;

interface WheelProps {
  count: number;
  /** 首尾相连 */
  loop?: boolean;
  value: number;
  /** 超过它的数字显示成灰色 */
  limit?: number;
  unit: string;
  onChange: (value: number) => void;
}

/** 一列滚轮：滚鼠标滚轮、拖动甩动，或点上下的数字 */
export function Wheel({ count, loop = false, value, limit, unit, onChange }: WheelProps) {
  const ref = useRef<HTMLDivElement>(null);
  const moveRef = useRef<(value: number) => void>(undefined);
  const initial = useEffectEvent(() => value);
  const change = useEffectEvent(onChange);
  const isOver = useEffectEvent((n: number) => limit !== undefined && n > limit);

  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    const items = [...el.querySelectorAll<HTMLElement>(`.${styles.item}`)];
    const model = new WheelModel(count, loop, initial());
    const listeners = new AbortController();
    let frame = 0;
    let last = 0;
    let scrolled = 0;
    let startY: number | null = null;
    let dragging = false;

    const draw = () => {
      const center = Math.round(model.pos);
      items.forEach((item, i) => {
        const n = center + i - (SLOTS - 1) / 2;
        const offset = n - model.pos;
        item.hidden = !loop && (n < 0 || n >= count);
        item.textContent = String(mod(n, count));
        item.classList.toggle(styles.over, isOver(mod(n, count)));
        item.style.opacity = String(Math.max(0, 1 - Math.abs(offset) * 0.3));
        item.style.transform = `perspective(700px) translateZ(${-WHEEL_RADIUS}px) rotateX(${-offset * WHEEL_STEP}deg) translateZ(${WHEEL_RADIUS}px)`;
      });
    };
    const tick = (t: number) => {
      model.step(reduced() ? 1000 : Math.max(0, Math.min(50, t - last)));
      last = t;
      draw();
      frame = model.settled ? 0 : requestAnimationFrame(tick);
    };
    const run = () => {
      draw();
      if (frame || model.settled) return;
      last = performance.now();
      frame = requestAnimationFrame(tick);
    };
    /** 操作滚轮，落到的数变了就报告出去 */
    const act = (action: () => void) => {
      const before = model.value;
      action();
      if (model.value !== before) change(model.value);
      run();
    };
    const on = <K extends keyof HTMLElementEventMap>(
      type: K,
      handler: (event: HTMLElementEventMap[K]) => void,
    ) => el.addEventListener(type, handler, { passive: false, signal: listeners.signal });

    on('wheel', (event) => {
      event.preventDefault();
      // 鼠标一格走一个数；触控板的小增量攒够再走
      scrolled =
        Math.abs(event.deltaY) >= 80 ? Math.sign(event.deltaY) : scrolled + event.deltaY / 30;
      const steps = Math.trunc(scrolled);
      scrolled -= steps;
      act(() => model.go(model.target + steps));
    });
    on('pointerdown', (event) => {
      if (event.button !== 0) return;
      el.setPointerCapture(event.pointerId);
      startY = event.clientY;
      dragging = false;
      model.grab(event.timeStamp);
    });
    on('pointermove', (event) => {
      if (startY === null) return;
      const moved = startY - event.clientY;
      dragging ||= Math.abs(moved) > 3;
      if (dragging) act(() => model.dragTo(moved / WHEEL_ITEM, event.timeStamp));
    });
    on('pointercancel', () => {
      dragging = true;
    });
    on('lostpointercapture', (event) => {
      if (startY === null) return;
      startY = null;
      act(() => {
        model.release(event.timeStamp);
        if (dragging) return;
        const rect = el.getBoundingClientRect();
        const sin = (event.clientY - rect.top - rect.height / 2) / WHEEL_RADIUS;
        const angle = Math.asin(Math.max(-1, Math.min(1, sin))) * (180 / Math.PI);
        model.go(Math.round(model.pos) + Math.round(angle / WHEEL_STEP));
      });
    });

    moveRef.current = (next) => {
      model.moveTo(next);
      run();
    };
    draw();
    return () => {
      listeners.abort();
      cancelAnimationFrame(frame);
    };
  }, [count, loop]);

  // limit 变了也要重画灰色
  useEffect(() => moveRef.current?.(value), [value, limit]);

  return (
    <div ref={ref} className={styles.wheel} aria-hidden="true">
      {Array.from({ length: SLOTS }, (_, i) => (
        <div key={i} className={styles.item} />
      ))}
      <span className={styles.unit}>{unit}</span>
    </div>
  );
}

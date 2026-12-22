import { type PointerEvent, type RefObject, useEffect, useRef } from 'react';
import { api } from '../../api/client';
import type { FloatPart, FloatView } from '../../api/types';

const partOf = (target: EventTarget | null): FloatPart => {
  if (!(target instanceof Element)) return 'body';
  return target.closest('.tg') ? 'toggle' : target.closest('.grip') ? 'grip' : 'body';
};

/**
 * 把按下、按着移动、松手报给后端：算点击、拖动还是缩放，窗口挪到哪，都由后端定。
 * 返回按下时要调用的函数。
 */
export function usePress(shape: RefObject<HTMLElement | null>, held: FloatView['held']) {
  const pointer = useRef<number | null>(null);

  // 真的拖起来了才捕获鼠标，移出窗口也收得到；单纯点一下，按钮照常有按下的样子
  useEffect(() => {
    if (!held || pointer.current === null) return;
    try {
      shape.current?.setPointerCapture(pointer.current);
    } catch {
      // 刚好松手了，或者拿不到：照样能拖，只是鼠标移出窗口时会断
    }
  }, [shape, held]);

  useEffect(() => {
    const move = () => {
      if (pointer.current !== null) void api.dragFloat();
    };
    const up = ({ clientX, clientY }: globalThis.PointerEvent) => {
      if (pointer.current === null) return;
      pointer.current = null;
      void api.releaseFloat(partOf(document.elementFromPoint(clientX, clientY)));
    };
    window.addEventListener('pointermove', move);
    window.addEventListener('pointerup', up);
    window.addEventListener('pointercancel', up);
    return () => {
      window.removeEventListener('pointermove', move);
      window.removeEventListener('pointerup', up);
      window.removeEventListener('pointercancel', up);
    };
  }, []);

  return (event: PointerEvent) => {
    if (event.button !== 0) return;
    pointer.current = event.pointerId;
    const k = window.devicePixelRatio;
    void api.pressFloat(partOf(event.target), { x: event.clientX * k, y: event.clientY * k });
  };
}

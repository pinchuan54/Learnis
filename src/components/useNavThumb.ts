import { useLayoutEffect, useRef } from 'react';

/**
 * 导航胶囊的选中片：盖在当前页那一项下面，换页时弹簧滑过去（样式见 GlobalNav.module.css）。
 * 直接改 DOM 上的 --x / --w，不让整个导航重渲染。
 */
export function useNavThumb(pathname: string) {
  const ref = useRef<HTMLSpanElement>(null);

  useLayoutEffect(() => {
    const thumb = ref.current;
    const nav = thumb?.parentElement;
    if (!thumb || !nav) return;
    const active = nav.querySelector<HTMLElement>('[aria-current]');
    thumb.hidden = !active;
    if (active) {
      thumb.style.setProperty('--x', `${active.offsetLeft}px`);
      thumb.style.setProperty('--w', `${active.offsetWidth}px`);
    }
    // 第一次摆好之后才开始带动画，启动时选中片不从左边滑进来
    const frame = requestAnimationFrame(() => (thumb.dataset.placed = ''));
    return () => cancelAnimationFrame(frame);
  }, [pathname]);

  return ref;
}

import { useLayoutEffect, useRef } from 'react';

/**
 * 导航胶囊的选中片：盖在当前页那一项下面，换页时弹簧滑过去（样式见 GlobalNav.module.css）。
 * 当前页的名称伸出来时各项宽度一直在变，所以盯着每一项的尺寸，变了就重新对齐。
 * 直接改 DOM 上的 --x / --w，不让整个导航每帧重渲染。
 */
export function useNavThumb(pathname: string) {
  const ref = useRef<HTMLSpanElement>(null);

  useLayoutEffect(() => {
    const thumb = ref.current;
    const nav = thumb?.parentElement;
    if (!thumb || !nav) return;
    const place = () => {
      const active = nav.querySelector<HTMLElement>('[aria-current]');
      thumb.hidden = !active;
      if (!active) return;
      thumb.style.setProperty('--x', `${active.offsetLeft}px`);
      thumb.style.setProperty('--w', `${active.offsetWidth}px`);
    };
    place();
    // 第一次摆好之后才开始带动画，启动时选中片不从左边滑进来
    const frame = requestAnimationFrame(() => (thumb.dataset.placed = ''));
    const observer = new ResizeObserver(place);
    for (const link of nav.querySelectorAll('a')) observer.observe(link);
    return () => {
      cancelAnimationFrame(frame);
      observer.disconnect();
    };
  }, [pathname]);

  return ref;
}

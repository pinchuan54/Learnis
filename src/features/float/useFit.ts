import { type RefObject, useEffect, useLayoutEffect, useRef } from 'react';
import { api } from '../../api/client';
import type { FloatShape } from '../../api/types';

/** 悬停展开 / 收起的过渡是 0.34 秒，过渡中量到的是半截的大小，等它走完再量 */
const SETTLE_MS = 400;

/**
 * 量悬浮窗收起时多大，交给后端摆窗口。窗口留足了悬停展开的余量，悬停时不动；
 * 只有内容真的变大变小（换形态、位数变化）才再报一次，调大小由后端按比例算。
 */
export function useFit(
  content: RefObject<HTMLElement | null>,
  options: {
    /** 悬停展开时多出的宽度 */
    growth: number;
    scale: number;
    /** 正展开着：量到的宽度里含展开的部分 */
    open: boolean;
  },
) {
  const latest = useRef(options);
  const toggledAt = useRef(0);
  useLayoutEffect(() => {
    latest.current = options;
  });
  useLayoutEffect(() => {
    toggledAt.current = performance.now();
  }, [options.open]);

  useEffect(() => {
    const el = content.current;
    if (!el) return;
    let sent: FloatShape | null = null;
    let timer = 0;
    const observer = new ResizeObserver(([entry]) => {
      const box = entry.borderBoxSize[0];
      const measure = () => {
        const { open, growth, scale } = latest.current;
        const width = box.inlineSize - (open ? growth : 0);
        const next = { width, height: box.blockSize, growth, scale };
        const k = sent ? scale / sent.scale : 1;
        const same = (['width', 'height', 'growth'] as const).every(
          (key) => sent && Math.abs(sent[key] * k - next[key]) < 0.5,
        );
        if (same) return;
        sent = next;
        void api.fitFloat(next);
      };
      window.clearTimeout(timer);
      const wait = toggledAt.current + SETTLE_MS - performance.now();
      if (wait > 0 && sent) timer = window.setTimeout(measure, wait);
      else measure();
    });
    observer.observe(el);
    return () => {
      observer.disconnect();
      window.clearTimeout(timer);
    };
  }, [content]);
}

import { useEffect, useState } from 'react';

/**
 * 主窗口关到托盘时页面会被销毁，再打开时要和只是藏起来过一样：翻到哪个月、选中哪个计划
 * 这类临时状态记在这里，销毁前交给后端，重新打开时还回来（`window.__LEARNIS_KEPT__`）。
 * 离开那一页就不留了，下次从默认开始。
 */
export const kept: Record<string, unknown> = { ...window.__LEARNIS_KEPT__ };

/** 和 useState 一样，只是关到托盘再打开时还在 */
export function useKept<T>(key: string, initial: T) {
  const [value, setValue] = useState(() => (key in kept ? (kept[key] as T) : initial));
  useEffect(() => {
    kept[key] = value;
    return () => {
      delete kept[key];
    };
  }, [key, value]);
  return [value, setValue] as const;
}

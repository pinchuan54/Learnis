import { useEffect, useState } from 'react';
import { useWindowVisible } from './useWindowVisible';

/**
 * 定时返回当前时间戳，用于计时器跳动。
 * `frame` 按屏幕刷新率更新（物理秒表指针平滑转动）；`enabled` 为 false 或窗口隐藏时停止更新。
 */
export function useNow(interval: number | 'frame' = 1000, enabled = true): number {
  const [now, setNow] = useState(() => Date.now());
  const visible = useWindowVisible();
  const active = enabled && visible;

  useEffect(() => {
    if (!active) return;
    if (interval === 'frame') {
      let id = requestAnimationFrame(function tick() {
        setNow(Date.now());
        id = requestAnimationFrame(tick);
      });
      return () => cancelAnimationFrame(id);
    }
    const syncId = requestAnimationFrame(() => setNow(Date.now()));
    const id = window.setInterval(() => setNow(Date.now()), interval);
    return () => {
      cancelAnimationFrame(syncId);
      window.clearInterval(id);
    };
  }, [interval, active]);

  return now;
}

import { listen } from '@tauri-apps/api/event';
import { useQueryClient } from '@tanstack/react-query';
import { useEffect } from 'react';
import { inTauri } from '../lib/platform';
import { DATA_CHANGED_EVENT, isOwnDataChange } from './dataChanged';

/**
 * 需要刷新数据的事件：
 * - 与 Rust 端 desktop::TIMER_CHANGED_EVENT 一致：托盘、快捷键、悬浮窗、通知按钮改变了计时，或者跨天了；
 * - 与 Rust 端 desktop::reminder::COUNTDOWN_REMINDER_EVENT 一致：倒计时归零提醒出现或被处理；
 * - 与 Rust 端 desktop::away::AWAY_EVENT 一致：离开卡片出现或被处理；
 * - 与 Rust 端 desktop::DATA_CHANGED_EVENT 一致：在悬浮窗上改了设置。
 */
const REFRESH_EVENTS = ['timer-changed', 'countdown-reminder', 'away', DATA_CHANGED_EVENT];

/** 后台改变了计时、提醒或设置就刷新数据，保持界面与后台一致 */
export function useBackendSync() {
  const queryClient = useQueryClient();

  useEffect(() => {
    if (!inTauri) return;
    let disposed = false;
    const unlisteners: (() => void)[] = [];
    for (const event of REFRESH_EVENTS) {
      listen(event, ({ payload }) => {
        if (event === DATA_CHANGED_EVENT && isOwnDataChange(payload)) return;
        void queryClient.invalidateQueries();
      })
        .then((fn) => {
          if (disposed) fn();
          else unlisteners.push(fn);
        })
        .catch(() => {});
    }
    return () => {
      disposed = true;
      for (const fn of unlisteners) fn();
    };
  }, [queryClient]);
}

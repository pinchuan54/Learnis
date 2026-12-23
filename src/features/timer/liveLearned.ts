import { emit } from '@tauri-apps/api/event';
import { useSyncExternalStore } from 'react';
import type { TimerDisplay } from '../../api/types';
import { inTauri } from '../../lib/platform';

/** 计时器表上正在显示的今天已学（含拖动中的调整），顶部计时胶囊跟着它走 */
export interface LiveLearned {
  planId: number;
  seconds: number;
}

/** 与 Rust 端 float::feed::LIVE_EVENT 一致 */
const LIVE_TIMER_EVENT = 'live-timer';

let current: LiveLearned | null = null;
/** 同时发给后端的读数（Rust 端 float::content::Live）：带正 / 倒计时和时刻，悬浮窗跟着主窗口实时变 */
let live: (LiveLearned & { display: TimerDisplay; at: number }) | null = null;
const listeners = new Set<() => void>();

const sendToFloat = () => {
  if (inTauri) void emit(LIVE_TIMER_EVENT, live).catch(() => {});
};

/**
 * 页面第一次画好时调用：没有表，就清掉上一个页面留下的读数。
 * 不能一打开就清：停在「今天」时马上又有表了，悬浮窗会变过去又变回来。
 */
export function settleLiveLearned(): void {
  if (!live) sendToFloat();
}

/** 计时面板每帧调用，离开时传 null；换了计划、跨过整秒或切换正 / 倒计时才通知 */
export function publishLiveLearned(next: (LiveLearned & { display: TimerDisplay }) | null): void {
  const value = next && { planId: next.planId, seconds: Math.floor(next.seconds + 1e-6) };
  if (
    value?.planId === current?.planId &&
    value?.seconds === current?.seconds &&
    next?.display === live?.display
  )
    return;
  current = value;
  live = next && value && { ...value, display: next.display, at: Date.now() };
  for (const listener of listeners) listener();
  sendToFloat();
}

export function useLiveLearned(): LiveLearned | null {
  return useSyncExternalStore(
    (listener) => {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    () => current,
  );
}

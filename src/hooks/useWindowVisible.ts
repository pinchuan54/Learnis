import { getCurrentWindow } from '@tauri-apps/api/window';
import { useSyncExternalStore } from 'react';
import { inTauri } from '../lib/platform';

const WINDOW_VISIBILITY_EVENT = 'window-visibility';

let initialized = false;
let docHidden = typeof document !== 'undefined' && document.visibilityState === 'hidden';
let tauriHidden = false;
const listeners = new Set<() => void>();

function syncRootAttribute(): void {
  if (typeof document === 'undefined') return;
  if (docHidden || tauriHidden) {
    document.documentElement.dataset.windowHidden = 'true';
  } else {
    delete document.documentElement.dataset.windowHidden;
  }
}

function notify(): void {
  syncRootAttribute();
  for (const listener of listeners) listener();
}

function ensureInitialized(): void {
  if (initialized || typeof document === 'undefined') return;
  initialized = true;
  docHidden = document.visibilityState === 'hidden';
  syncRootAttribute();

  document.addEventListener('visibilitychange', () => {
    const next = document.visibilityState === 'hidden';
    if (next === docHidden) return;
    docHidden = next;
    notify();
  });

  if (!inTauri) return;
  const win = getCurrentWindow();
  // 只跟踪主窗口的托盘隐藏与最小化状态；悬浮窗打开后由自身控制显示，关闭即销毁
  if (win.label !== 'main') return;

  void win
    .listen<boolean>(WINDOW_VISIBILITY_EVENT, ({ payload }) => {
      const next = !payload;
      if (next === tauriHidden) return;
      tauriHidden = next;
      notify();
    })
    .catch(() => {});

  void Promise.all([win.isVisible(), win.isMinimized()])
    .then(([visible, minimized]) => {
      const next = !visible || minimized;
      if (next === tauriHidden) return;
      tauriHidden = next;
      notify();
    })
    .catch(() => {});
}

function subscribe(listener: () => void): () => void {
  ensureInitialized();
  listeners.add(listener);
  return () => listeners.delete(listener);
}

function getSnapshot(): boolean {
  ensureInitialized();
  return !docHidden && !tauriHidden;
}

/** 当前窗口是否可见（未隐藏到托盘、未最小化且页面未被系统隐藏） */
export function useWindowVisible(): boolean {
  return useSyncExternalStore(subscribe, getSnapshot, () => true);
}

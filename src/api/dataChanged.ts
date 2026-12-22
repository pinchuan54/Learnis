import { emit } from '@tauri-apps/api/event';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { inTauri } from '../lib/platform';

/**
 * 数据变化的通知：主窗口改了数据，后端收到后更新悬浮窗；在悬浮窗上改了设置，后端发给主窗口。
 * 事件里带上发出方的标签，自己发的已经刷新过，收到时忽略。
 */
export const DATA_CHANGED_EVENT = 'data-changed';

const selfLabel = inTauri ? getCurrentWindow().label : '';

export function broadcastDataChanged() {
  if (inTauri) void emit(DATA_CHANGED_EVENT, selfLabel).catch(() => {});
}

export function isOwnDataChange(source: unknown) {
  return source === selfLabel;
}

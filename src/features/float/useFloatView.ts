import { listen } from '@tauri-apps/api/event';
import { useEffect, useState } from 'react';
import { api } from '../../api/client';
import type { FloatView } from '../../api/types';

/** 和 Rust 端 float::web 里的事件名一致 */
const VIEW_EVENT = 'float-view';
const SHOWN_EVENT = 'float-shown';

/** 后端推来的内容（计时中每到整秒一份，有变化马上一份；第一份到之前是 null），和窗口显示出来了没有 */
export function useFloatView() {
  const [view, setView] = useState<FloatView | null>(null);
  const [shown, setShown] = useState(false);
  useEffect(() => {
    const listening = Promise.all([
      listen<FloatView>(VIEW_EVENT, ({ payload }) => setView(payload)),
      listen(SHOWN_EVENT, () => setShown(true)),
    ]);
    void listening.then(() => api.floatReady());
    return () => void listening.then((stops) => stops.forEach((stop) => stop()));
  }, []);
  return { view, shown };
}

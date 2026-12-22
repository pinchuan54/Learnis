import { listen } from '@tauri-apps/api/event';
import { useEffect, useState } from 'react';
import { api } from '../../api/client';
import type { FloatView } from '../../api/types';

/** 与 Rust 端 float::feed::VIEW_EVENT 一致 */
const VIEW_EVENT = 'float-view';

/** 后端推来的内容：计时中每到整秒一份，有变化马上一份；第一份到之前是 null */
export function useFloatView() {
  const [view, setView] = useState<FloatView | null>(null);
  useEffect(() => {
    const unlisten = listen<FloatView>(VIEW_EVENT, ({ payload }) => setView(payload));
    void unlisten.then(() => api.floatReady());
    return () => void unlisten.then((stop) => stop());
  }, []);
  return view;
}

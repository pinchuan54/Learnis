import { listen } from '@tauri-apps/api/event';
import { useEffect, useState } from 'react';
import { api } from '../../api/client';
import { inTauri } from '../../lib/platform';

/** 悬浮窗开着没有：先问一次后端（启动时可能已经打开），之后跟着 float-open 事件（true / false） */
export function useFloatOpen() {
  const [open, setOpen] = useState(false);
  useEffect(() => {
    if (!inTauri) return;
    const unlisten = listen<boolean>('float-open', ({ payload }) => setOpen(payload));
    api.floatIsOpen().then(setOpen, () => {});
    return () => void unlisten.then((stop) => stop());
  }, []);
  return open;
}

import { getCurrentWindow } from '@tauri-apps/api/window';
import { useIsFetching } from '@tanstack/react-query';
import { type RefObject, useEffect, useRef } from 'react';
import { api, isWaiting } from '../api/client';
import { settleLiveLearned } from '../features/timer/liveLearned';
import { kept } from '../lib/kept';
import { inTauri } from '../lib/platform';

/** 与 Rust 端 desktop::main_window::LEAVING_EVENT 一致 */
const LEAVING_EVENT = 'main-leaving';
/** 页面正忙：开着面板（可能填到一半）、正按着计时器拖动 */
const BUSY = 'dialog[open], .dial-grabbing';

/**
 * 主窗口关到托盘就销毁，要看时再建（见 Rust 端 desktop/main_window.rs）。页面配合两件事：
 * 第一次画好了说一声，窗口才显示；收起后后端来问，正忙就请它等等，不忙就交出停在哪。
 * `content` 是滚动的内容区。
 */
export function useMainWindow(content: RefObject<HTMLElement | null>) {
  const loading = useIsFetching() > 0;
  const painted = useRef(false);

  useEffect(() => {
    if (!inTauri || loading || painted.current) return;
    // 一批数据到了可能又引出下一批，过两帧还没有新的才算画好
    let frame = requestAnimationFrame(() => {
      frame = requestAnimationFrame(() => {
        painted.current = true;
        content.current?.scrollTo(0, Number(kept.scroll ?? 0));
        settleLiveLearned();
        void api.mainWindowReady();
      });
    });
    return () => cancelAnimationFrame(frame);
  }, [content, loading]);

  useEffect(() => {
    if (!inTauri) return;
    const unlisten = getCurrentWindow().listen(LEAVING_EVENT, () => {
      const busy = isWaiting() || document.querySelector(BUSY) !== null;
      const scroll = content.current?.scrollTop ?? 0;
      void api.leaveMainWindow(
        busy ? null : { hash: window.location.hash, kept: { ...kept, scroll } },
      );
    });
    return () => void unlisten.then((stop) => stop());
  }, [content]);
}

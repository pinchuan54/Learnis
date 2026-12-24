import { getCurrentWindow } from '@tauri-apps/api/window';
import { useIsFetching } from '@tanstack/react-query';
import { type RefObject, useEffect, useRef } from 'react';
import { api, isWaiting } from '../api/client';
import { useWindowVisible } from '../hooks/useWindowVisible';
import { kept } from '../lib/kept';
import { inTauri } from '../lib/platform';

/** 与 Rust 端 desktop::main_window::LEAVING_EVENT 一致 */
const LEAVING_EVENT = 'main-leaving';
/** 页面正忙：开着面板（可能填到一半）、正按着计时器拖动 */
const BUSY = 'dialog[open], .dial-grabbing';

/**
 * 主窗口关到托盘先藏着，过一会儿销毁，要看时再建（见 Rust 端 desktop/main_window.rs）。页面配合两件事：
 * 每次要看时画好了说一声，窗口才显示；要销毁前后端来问，正忙就请它等等，不忙就交出停在哪。
 * `content` 是滚动的内容区。
 */
export function useMainWindow(content: RefObject<HTMLElement | null>) {
  const loading = useIsFetching() > 0;
  const visible = useWindowVisible();
  const restored = useRef(false);
  const painted = useRef(false);

  useEffect(() => {
    if (!visible) painted.current = false;
    if (!inTauri || !visible || loading || painted.current) return;
    // 一批数据到了可能又引出下一批，过两帧还没有新的才算画好
    let frame = requestAnimationFrame(() => {
      frame = requestAnimationFrame(() => {
        painted.current = true;
        // 重新建的才要还原，藏起来过的还停在原处
        if (!restored.current) content.current?.scrollTo(0, Number(kept.scroll ?? 0));
        restored.current = true;
        void api.mainWindowReady();
      });
    });
    return () => cancelAnimationFrame(frame);
  }, [content, loading, visible]);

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

import { useQuery } from '@tanstack/react-query';
import { useLayoutEffect } from 'react';
import { api } from '../api/client';
import { queryKeys, useSettings } from '../api/hooks';
import type { WindowMaterial } from '../api/types';
import { inTauri } from '../lib/platform';

/**
 * 页面渲染前读的材质记号（见 public/theme-init.js）：开着系统材质时存「透出多少」（0–1），
 * 没开就不存。启动时先按上次的样子画，不用等后端回话，窗口不会先实色再变透。
 */
export const MATERIAL_STORAGE_KEY = 'learnis.material';

/**
 * 主窗口的系统材质（#73）：按设置让后端开 Mica / Acrylic。
 * 开成了页面底色就按不透明度透出材质（`html[data-material]` 和 `--material-glass`，见 tokens.css）；
 * 没开成（Windows 11 22H2 以前、其他平台、浏览器预览）用实色。
 */
export function useWindowMaterial(): void {
  const { data: settings } = useSettings();
  const on = useMaterialQuery(settings?.windowMaterial);
  const opacity = settings?.windowOpacity;
  useLayoutEffect(() => {
    // 后端还没回话时保持 theme-init.js 按上次画的样子
    if (on === undefined || opacity === undefined) return;
    const root = document.documentElement;
    const glass = on ? String(1 - opacity / 100) : null;
    if (glass === null) {
      delete root.dataset.material;
      root.style.removeProperty('--material-glass');
    } else {
      root.dataset.material = '';
      root.style.setProperty('--material-glass', glass);
    }
    try {
      if (glass === null) localStorage.removeItem(MATERIAL_STORAGE_KEY);
      else localStorage.setItem(MATERIAL_STORAGE_KEY, glass);
    } catch {
      // 存储不可用时只是启动时多一次实色
    }
  }, [on, opacity]);
}

/** 系统材质开着没有（设置页用；后端还没回话时当作没开） */
export function useWindowMaterialOn(): boolean {
  const { data: settings } = useSettings();
  return useMaterialQuery(settings?.windowMaterial) ?? false;
}

/** 按所选材质让后端开一次，结果按材质缓存（两个钩子共用） */
function useMaterialQuery(material: WindowMaterial | undefined): boolean | undefined {
  return useQuery({
    queryKey: [...queryKeys.windowMaterial, material],
    queryFn: api.syncWindowMaterial,
    enabled: inTauri && material !== undefined,
    staleTime: Infinity,
  }).data;
}

import { api } from '../../api/client';
import { inTauri } from '../../lib/platform';

/** v0.3.8 以前，悬浮窗的位置存在网页的本地存储里 */
const OLD_KEY = 'learnis.float.placement';

/** 主窗口打开时把旧位置交给后端，交完就删 */
export function handOverPlacement() {
  const saved = window.localStorage.getItem(OLD_KEY);
  if (!inTauri || !saved) return;
  Promise.resolve(saved)
    .then((json) => api.importFloatPlacement(JSON.parse(json)))
    .catch(() => {}) // 内容坏了就用默认位置
    .finally(() => window.localStorage.removeItem(OLD_KEY));
}

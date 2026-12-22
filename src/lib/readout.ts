import type { TimerDisplay } from '../api/types';

/**
 * 计时器上显示什么。主窗口的电子表、物理秒表和悬浮窗都从这里取，不要在别处再判断一遍：
 * - 正计时显示今天已学；倒计时显示剩余，学过目标后显示额外学习，前面加「+」；
 * - 学过目标后数字变成超时橙，正计时也一样；
 * - 今天没有目标时，倒计时按正计时显示。
 *
 * learned 是已保存的今天已学（秒）；adjusting 是正在拨动、还没落定的部分，悬浮窗没有。
 */
export function readout(
  display: TimerDisplay,
  targetSeconds: number,
  learned: number,
  adjusting = 0,
) {
  const countDown = display === 'countDown' && targetSeconds > 0;
  const over = targetSeconds > 0 && learned + adjusting > targetSeconds;
  const extra = countDown && over;
  // 多学 1 秒，表上的数加 1 还是减 1
  const dir = countDown && !over ? -1 : 1;
  return {
    /** 实际采用的显示方式 */
    display: countDown ? ('countDown' as const) : ('countUp' as const),
    label: extra ? '额外学习' : countDown ? '剩余' : '今天已学',
    sign: extra ? '+' : '',
    /** 表上的数，和正在拨动的部分（同方向） */
    seconds: dir * (learned - (countDown ? targetSeconds : 0)),
    offset: dir * adjusting,
    over,
    dir,
  };
}

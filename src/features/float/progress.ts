/** 今天的进度在悬浮窗上怎么摆（纯计算，配单元测试）。进度走到哪、亮哪一段由后端算好 */

/** 液体 / 细线的位移：整条宽度为 100%，正计时从左边伸出来，倒计时（drain）从「现在」往右铺 */
export function liquidShift(progress: number, drain: boolean): string {
  return `translateX(${(drain ? progress : progress - 1) * 100}%)`;
}

/** 进度环（路径长 100）：正计时从 12 点画到「现在」，倒计时从「现在」画到 12 点 */
export function arcStyle(progress: number, drain: boolean) {
  const length = drain ? 1 - progress : progress;
  return {
    strokeDashoffset: drain ? -progress * 100 : 100 - progress * 100,
    opacity: length === 0 ? 0 : undefined,
  };
}

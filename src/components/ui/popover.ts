const GAP = 6;

/** 弹层贴着触发元素：下面放不下就放上面，左右不超出窗口 */
export function popoverPosition(trigger: Element, width: number, height: number) {
  const rect = trigger.getBoundingClientRect();
  const below = rect.bottom + GAP;
  return {
    top: below + height > window.innerHeight ? Math.max(GAP, rect.top - GAP - height) : below,
    left: Math.max(GAP, Math.min(rect.left, window.innerWidth - width - GAP)),
  };
}

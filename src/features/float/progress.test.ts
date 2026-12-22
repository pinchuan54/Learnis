import { describe, expect, it } from 'vitest';
import { arcStyle, liquidShift } from './progress';

describe('液体和进度环', () => {
  it('正计时从左边伸出来，倒计时从「现在」往右铺', () => {
    expect(liquidShift(0.25, false)).toBe('translateX(-75%)');
    expect(liquidShift(0.25, true)).toBe('translateX(25%)');
  });

  it('进度环正计时画 12 点到现在，倒计时画现在到 12 点，长度为 0 时隐藏', () => {
    expect(arcStyle(0.25, false)).toEqual({ strokeDashoffset: 75, opacity: undefined });
    expect(arcStyle(0.25, true)).toEqual({ strokeDashoffset: -25, opacity: undefined });
    expect(arcStyle(0, false).opacity).toBe(0);
    expect(arcStyle(1, true).opacity).toBe(0);
  });
});

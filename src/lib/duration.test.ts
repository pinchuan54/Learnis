import { describe, expect, it } from 'vitest';
import { capMinutes, splitMinutes, toMinutes } from './duration';

describe('duration', () => {
  it('分钟数和 [小时, 分钟] 互换', () => {
    expect(splitMinutes(61)).toEqual([1, 1]);
    expect(splitMinutes(0)).toEqual([0, 0]);
    expect(toMinutes([1, 1])).toBe(61);
  });

  it('删空了按 0 算，前面多打的 0 不影响', () => {
    expect(toMinutes(['', '1'])).toBe(1);
    expect(toMinutes(['02', '1'])).toBe(121);
  });

  it('分钟满 60 进位', () => {
    expect(splitMinutes(toMinutes(['1', '90']))).toEqual([2, 30]);
  });

  it('不超过上限，也不小于 0', () => {
    expect(capMinutes(359, 301)).toBe(301);
    expect(capMinutes(-60, 301)).toBe(0);
    expect(capMinutes(120, 301)).toBe(120);
  });
});

import { describe, expect, it } from 'vitest';
import type { TimerDisplay } from '../api/types';
import cases from './readout.cases.json';
import { readingOf } from './reading';

const HOUR = 3600;
const color = (level: number) => `第 ${level} 轮`;
const read = (learned: number, display: TimerDisplay = 'countUp') =>
  readingOf(display, HOUR, learned, true, color);

describe('readingOf', () => {
  // 后端给悬浮窗的那份（float/reading.rs）读的是同一张表
  it.each(cases)('$name', ({ display, target, learned, reading }) => {
    const whole = readingOf(display as TimerDisplay, target, learned, true, color);
    expect(whole).toMatchObject(reading);
  });

  it('不满一秒的部分跟着表上的数走', () => {
    expect(readingOf('countDown', 60, 10.25, true, color)).toMatchObject({
      seconds: 49.75,
      studied: 10.25,
      texts: { clock: '0:50' },
    });
    expect(readingOf('countUp', 60, 10.25, true, color).seconds).toBe(10.25);
  });

  it('倒计时减到 0 以后，指针马上掉头往前走，不会先倒过 0 再跳回来', () => {
    for (const learned of [58.5, 59.75, 60, 60.25, 61.5]) {
      const { seconds, heading } = readingOf('countDown', 60, learned, true, color);
      expect([seconds, heading]).toEqual([Math.abs(60 - learned), learned < 60 ? -1 : 1]);
    }
    // 0 是减下来的，这一下数字照样往回滚
    expect(readingOf('countDown', 60, 60, true, color)).toMatchObject({
      dir: -1,
      texts: { clock: '0:00' },
    });
  });

  it('学过目标后一轮一轮加深，下面垫着上一轮', () => {
    expect(read(900).colors).toEqual({ plan: '第 0 轮', accent: '第 0 轮', under: '第 0 轮' });
    expect(read(4500)).toMatchObject({
      state: { level: 1, under: true },
      colors: { accent: '第 1 轮', under: '第 0 轮' },
    });
    expect(read(8100)).toMatchObject({
      progress: 0.25,
      state: { level: 2, under: true },
      colors: { accent: '第 2 轮', under: '第 1 轮' },
    });
    // 到第 3 轮不再加深
    expect(read(6 * HOUR + 1800)).toMatchObject({
      progress: 0.5,
      state: { level: 3 },
      colors: { accent: '第 3 轮', under: '第 2 轮' },
    });
  });

  it('没到头就不会提前变空或填满', () => {
    expect(read(0).progress).toBe(0);
    expect(read(1).progress).toBeGreaterThan(0);
    expect(read(HOUR - 1).progress).toBeLessThan(1);
    expect(read(HOUR).progress).toBe(1);
  });
});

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

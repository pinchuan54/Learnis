import { describe, expect, it } from 'vitest';
import type { TimerDisplay } from '../api/types';
import { formatClock } from './format';
import { readout } from './readout';

const HOUR = 3600;

describe('readout', () => {
  // 主窗口和悬浮窗都照这张表显示
  it.each<[string, TimerDisplay, number, number, string, string, boolean]>([
    ['倒计时显示剩余', 'countDown', HOUR, 1802, '剩余', '00:29:58', false],
    ['倒计时刚好学满', 'countDown', HOUR, HOUR, '剩余', '00:00:00', false],
    ['倒计时学过目标，显示多学的', 'countDown', HOUR, 3662, '额外学习', '+00:01:02', true],
    ['正计时显示已学', 'countUp', HOUR, 1802, '今天已学', '00:30:02', false],
    ['正计时学过目标，只变色', 'countUp', HOUR, 3662, '今天已学', '01:01:02', true],
    ['没有目标，倒计时按正计时显示', 'countDown', 0, 3662, '今天已学', '01:01:02', false],
    ['没有目标的正计时', 'countUp', 0, 3662, '今天已学', '01:01:02', false],
  ])('%s', (_, display, target, learned, label, text, over) => {
    const shown = readout(display, target, learned);
    expect(shown.label).toBe(label);
    expect(shown.sign + formatClock(shown.seconds)).toBe(text);
    expect(shown.over).toBe(over);
  });

  it('倒计时的剩余往上拨等于少学，其他都是多学', () => {
    expect(readout('countDown', HOUR, 1802).dir).toBe(-1);
    expect(readout('countDown', HOUR, 3662).dir).toBe(1);
    expect(readout('countDown', 0, 1802).dir).toBe(1);
    expect(readout('countUp', HOUR, 1802).dir).toBe(1);
  });

  it('正在拨动的部分和表上的数同方向，拨过目标时转成额外学习', () => {
    expect(readout('countDown', 7500, 3180, 60)).toMatchObject({ seconds: 4320, offset: -60 });
    expect(readout('countUp', 7500, 3180, 60)).toMatchObject({ seconds: 3180, offset: 60 });
    // 表上是 -20 + 50 = 30 秒
    expect(readout('countDown', 7500, 7480, 50)).toMatchObject({
      label: '额外学习',
      seconds: -20,
      offset: 50,
    });
  });
});

import { describe, expect, it } from 'vitest';
import type { TimerDisplay } from '../api/types';
import cases from './readout.cases.json';
import { readout } from './readout';

const HOUR = 3600;

describe('readout', () => {
  // 主窗口和悬浮窗都照这张表显示；悬浮窗的规则在 Rust 里（float/reading.rs），测试读的是同一张表
  it.each(cases)('$name', ({ display, target, learned, shown }) => {
    // toEqual 会把 -0 和 0 当成两个数，先加 0
    const { seconds, ...rest } = readout(display as TimerDisplay, target, learned);
    expect({ ...rest, seconds: seconds + 0 }).toMatchObject(shown);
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

  it('没学满之前，倒计时往上拨等于少学', () => {
    expect(readout('countDown', HOUR, HOUR - 1).dir).toBe(-1);
    expect(readout('countDown', HOUR, HOUR - 1, 2).dir).toBe(1);
  });
});

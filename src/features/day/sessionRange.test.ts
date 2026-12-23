import { describe, expect, it } from 'vitest';
import type { Session } from '../../api/types';
import { sessionRange } from './sessionRange';

const ZONE = 'Asia/Shanghai';
const DAY = '2026-12-22';
/** 上海时间 12 月 22 日的这一刻 */
const at = (h: number, m: number, s: number, ms = 0) => Date.UTC(2026, 11, 22, h - 8, m, s, ms);
const range = (start: string, end: string, was?: Session) =>
  sessionRange(DAY, start, end, ZONE, was);

describe('sessionRange', () => {
  it('精确到秒，不写秒按 0 秒算', () => {
    expect(range('09:00', '09:01:20')).toEqual({
      startAt: at(9, 0, 0),
      endAt: at(9, 1, 20),
      nextDay: false,
      seconds: 80,
    });
    expect(range('09:00:00', '09:00').nextDay).toBe(false);
  });

  it('结束早于开始才算第二天；同一刻是 0 秒，不是 24 小时', () => {
    expect(range('23:00:00', '01:00:00')).toMatchObject({ nextDay: true, seconds: 7200 });
    expect(range('01:32:00', '01:32:00')).toMatchObject({ nextDay: false, seconds: 0 });
  });

  const short: Session = {
    id: 1,
    planId: 1,
    startAt: at(1, 32, 5, 300),
    endAt: at(1, 32, 41, 700),
    heldMs: 6400,
    source: 'timer',
    note: '',
  };

  it('没动时间：原来的时刻一毫秒不差，时长扣掉按住的', () => {
    expect(range('01:32:05', '01:32:41', short)).toEqual({
      startAt: short.startAt,
      endAt: short.endAt,
      nextDay: false,
      seconds: 30,
    });
    // 超过一天的也不变
    const long = { ...short, endAt: at(1, 32, 41, 700) + 86_400_000 };
    expect(range('01:32:05', '01:32:41', long).endAt).toBe(long.endAt);
  });

  it('动了时间：以填的为准，不再扣按住的；没动的那一头保留零头', () => {
    expect(range('01:32:05', '01:33:00', short)).toEqual({
      startAt: short.startAt,
      endAt: at(1, 33, 0),
      nextDay: false,
      seconds: 54.7,
    });
  });

  it('时间清空了也不出错', () => {
    expect(range('', '10:00').seconds).toBe(36_000);
  });
});

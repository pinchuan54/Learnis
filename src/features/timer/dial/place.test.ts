import { describe, expect, it } from 'vitest';
import type { DialFrame } from './controller';
import { between, type Place, placeOf, rolling, SWITCH } from './place';

const frame = (over: Partial<DialFrame>) =>
  ({
    display: 'countUp',
    targetSeconds: 7200,
    learnedLive: 3725.5,
    learnedShown: 3725,
    offset: 0,
    mode: 'idle',
    unit: 1,
    ...over,
  }) as DialFrame;

describe('placeOf', () => {
  it('指针跟着连续的时间，数字跟着走秒的动画', () => {
    const { turns, reels } = placeOf(frame({}));
    expect(turns.minute).toBeCloseTo(5.5 / 60);
    expect(turns.hour).toBeCloseTo(125.5 / 3600);
    expect(turns.halfday).toBeCloseTo(3725.5 / 43200);
    expect(reels).toEqual([0, 1, 0, 2, 0, 5]);
  });

  it('倒计时转的是还剩多少', () => {
    const { turns } = placeOf(frame({ display: 'countDown' }));
    expect(turns.minute).toBeCloseTo(54.5 / 60);
  });

  it('拖过头也不会转到 0 以前', () => {
    const { turns } = placeOf(frame({ mode: 'drag', unit: 60, offset: -4000 }));
    expect(turns.minute).toBe(0);
  });
});

describe('切换正 / 倒计时', () => {
  const at = (minute: number, tens: number): Place => ({
    turns: { minute, hour: 0, halfday: 0 },
    reels: [0, 0, 0, 0, tens, 0],
  });

  it('从原来的位置出发，走到新的位置', () => {
    const [from, to] = [at(0.2, 1), at(0.4, 3)];
    expect(between(from, to, 0).turns.minute).toBeCloseTo(0.2);
    expect(between(from, to, 0).reels[4]).toBeCloseTo(1);
    const end = between(from, to, SWITCH);
    expect(end.turns.minute).toBeCloseTo(0.4);
    expect(end.reels[4]).toBeCloseTo(3, 2);
  });

  it('走最短的方向：可以从 0 的另一边绕过去', () => {
    const { turns, reels } = between(at(0.9, 5), at(0.1, 1), 0.1);
    // 从 0.9 往前经过 1 到 0.1；秒的十位是六进制，从 5 往上经过 0 到 1
    expect(turns.minute > 0.9 || turns.minute < 0.1).toBe(true);
    expect(reels[4] > 5 || reels[4] < 1).toBe(true);
  });
});

describe('rolling', () => {
  it('每一位往下一个数滚，到头回到 0', () => {
    expect(rolling([[0, 9.25, 5.5, 3, 0, 10]])).toEqual([
      ['0', '1', [0]],
      ['9', '0', [0.25]],
      ['5', '0', [0.5]],
      ['3', '4', [0]],
      ['0', '1', [0]],
      ['0', '1', [0]],
    ]);
  });

  it('接下来的几个时刻一起给：往回滚也从整格出发，途中不换字', () => {
    // 倒计时从 00:01:00 往下走：分个位 1 → 0，秒十位 0 → 5，秒个位 0 → 9
    const track = [60, 59.75, 59.5].map((learnedShown) => placeOf(frame({ learnedShown })).reels);
    expect(rolling(track).slice(3)).toEqual([
      ['0', '1', [1, 0.75, 0.5]],
      ['5', '0', [1, 0.75, 0.5]],
      ['9', '0', [1, 0.75, 0.5]],
    ]);
  });
});

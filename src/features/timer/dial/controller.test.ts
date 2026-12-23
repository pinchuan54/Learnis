import { afterEach, describe, expect, it, vi } from 'vitest';
import { DAMPED_WHEEL, type FeelPreset } from '../feel/preset';
import { DialController, type DialServerState } from './controller';

const FRAME = 1000 / 120;

function setup(overrides: Partial<DialServerState> = {}, preset: FeelPreset = DAMPED_WHEEL) {
  const calls: string[] = [];
  const controller = new DialController(
    {
      stopTimer: async () => calls.push('stop'),
      addCorrection: async (planId, seconds, resume) =>
        calls.push(`correction ${planId} ${seconds} ${resume}`),
      refresh: async () => calls.push('refresh'),
      onError: (error) => {
        throw error;
      },
    },
    preset,
  );
  controller.setServer({
    planId: 7,
    targetSeconds: 7500,
    display: 'countUp',
    running: true,
    studiedSeconds: 3180,
    studiedAt: 0,
    dayStartMs: -15 * 3600 * 1000,
    ...overrides,
  });
  return { controller, calls };
}

/** 在「分」这一栏上拖 minutes 分钟（表上的数往上为正），用时 ms */
function dragMinutes(controller: DialController, minutes: number, ms: number, t0: number): number {
  const frames = Math.round(ms / FRAME);
  let t = t0;
  for (let i = 0; i < frames; i++) {
    t += FRAME;
    controller.drag((minutes * 60) / frames, t);
    controller.tick(t);
  }
  return t;
}

const flush = () => new Promise((resolve) => setTimeout(resolve, 0));

describe('DialController', () => {
  it('按住先暂停，松手时当场记修正并接着计时，请求按顺序发出', async () => {
    const { controller, calls } = setup();
    controller.tick(1000);
    controller.grab('digital', 'minute', 60, 1000);
    // 按住期间计时停住
    expect(controller.learnedAt(5000)).toBeCloseTo(3181, 5);
    // 停表请求先完成也不刷新：界面仍当作在计时，暂停按钮和顶部胶囊不变
    await flush();
    expect(calls).toEqual(['stop']);
    const t = dragMinutes(controller, 2.4, 400, 1000);
    // 帧数据带着计划和拖动中的已学，顶部胶囊跟着走
    const frame = controller.tick(t);
    expect(frame?.planId).toBe(7);
    expect((frame?.learnedLive ?? 0) + (frame?.offset ?? 0)).toBeGreaterThan(3181 + 60);
    // 停住一会儿再松手：顺着方向落到 +3 分钟
    controller.release(t + 300);
    expect(controller.learnedAt(t + 300)).toBeCloseTo(3181 + 180, 5);
    // 松手后接着计时
    expect(controller.learnedAt(t + 1300)).toBeCloseTo(3181 + 180 + 1, 5);
    await flush();
    await flush();
    expect(calls).toEqual(['stop', 'correction 7 180 true', 'refresh']);
  });

  it('倒计时下把剩余往上拨等于少学，徽标显示这一轮的合计', async () => {
    const { controller, calls } = setup({ display: 'countDown', running: false });
    controller.tick(0);
    controller.grab('analog', 'minute', 60, 0);
    const t = dragMinutes(controller, 3, 400, 0);
    controller.release(t + 300);
    const frame = controller.tick(t + 320);
    expect(frame?.badge).toMatchObject({
      visible: true,
      owner: 'analog',
      sum: -180,
      canUndo: true,
    });
    await flush();
    expect(calls).toEqual(['correction 7 -180 false', 'refresh']);
  });

  it('撤销整轮：发出相反的修正，本地合计马上退回去', async () => {
    const { controller, calls } = setup({ running: false });
    controller.tick(0);
    controller.nudge('digital', 'second', 1, 5, 0);
    controller.nudge('digital', 'minute', 60, 1, 10);
    expect(controller.learnedAt(20)).toBe(3180 + 65);
    controller.undo();
    expect(controller.learnedAt(20)).toBe(3180);
    await flush();
    await flush();
    expect(calls).toEqual([
      'correction 7 5 false',
      'correction 7 60 false',
      'correction 7 -65 false',
      'refresh',
    ]);
  });

  it('不能扣到 0 以下', () => {
    const { controller } = setup({ running: false, studiedSeconds: 100 });
    controller.tick(0);
    controller.nudge('digital', 'minute', 60, -5, 0);
    expect(controller.learnedAt(0)).toBe(0);
  });
});

describe('DialController 按需调度', () => {
  const rafQueue = new Map<number, FrameRequestCallback>();
  let nextRafId = 1;

  function mockRaf() {
    rafQueue.clear();
    nextRafId = 1;
    vi.stubGlobal('requestAnimationFrame', (cb: FrameRequestCallback) => {
      const id = nextRafId++;
      rafQueue.set(id, cb);
      return id;
    });
    vi.stubGlobal('cancelAnimationFrame', (id: number) => {
      rafQueue.delete(id);
    });
  }

  function flushOneRaf(nowMs?: number) {
    const entries = [...rafQueue.entries()];
    rafQueue.clear();
    for (const [, cb] of entries) cb(nowMs ?? Date.now());
  }

  afterEach(() => {
    vi.useRealTimers();
    vi.unstubAllGlobals();
  });

  it('未计时静止时画完首帧即停止预约 rAF 和定时器', () => {
    vi.useFakeTimers();
    vi.setSystemTime(1000);
    mockRaf();
    const { controller } = setup({ running: false, studiedAt: 1000 });
    let frames = 0;
    controller.subscribe(() => {
      frames += 1;
    });
    controller.start();
    expect(rafQueue.size).toBe(1);
    flushOneRaf();
    expect(frames).toBe(1);
    expect(rafQueue.size).toBe(0);
    expect(vi.getTimerCount()).toBe(0);
    controller.stop();
  });

  it('电子计时器在短走秒预设下只在跨整秒时唤醒，收敛后停 rAF 等下一整秒', () => {
    vi.useFakeTimers();
    vi.setSystemTime(1000);
    mockRaf();
    const { controller } = setup(
      { running: true, studiedAt: 1000 },
      { ...DAMPED_WHEEL, tickMs: 250 },
    );
    controller.start();
    flushOneRaf();
    // 刚同步完整秒，弹簧已静止：不再连续预约 rAF，而是预约下一次整秒唤醒
    expect(rafQueue.size).toBe(0);
    expect(vi.getTimerCount()).toBe(1);

    // 推进到下一整秒：定时器唤醒 rAF，弹簧收敛后停帧并预约下一次整秒
    vi.advanceTimersByTime(1000);
    expect(rafQueue.size).toBe(1);
    let steps = 0;
    while (rafQueue.size > 0 && steps < 60) {
      vi.advanceTimersByTime(16);
      flushOneRaf();
      steps += 1;
    }
    expect(steps).toBeGreaterThan(1);
    expect(steps).toBeLessThan(60);
    expect(rafQueue.size).toBe(0);
    expect(vi.getTimerCount()).toBe(1);
    controller.stop();
  });

  it('默认预设暂停后，走秒弹簧收敛即彻底停止 rAF 与定时器', () => {
    vi.useFakeTimers();
    vi.setSystemTime(1000);
    mockRaf();
    const { controller } = setup({ running: true, studiedSeconds: 100, studiedAt: 1000 });
    controller.start();
    flushOneRaf();
    // 跨过 1 秒启动走秒弹簧，随即暂停计时
    vi.advanceTimersByTime(1000);
    flushOneRaf();
    controller.setServer({
      planId: 7,
      targetSeconds: 7500,
      display: 'countUp',
      running: false,
      studiedSeconds: 101,
      studiedAt: 2000,
      dayStartMs: -15 * 3600 * 1000,
    });
    let steps = 0;
    while (rafQueue.size > 0 && steps < 300) {
      vi.advanceTimersByTime(16);
      flushOneRaf();
      steps += 1;
    }
    expect(steps).toBeGreaterThan(1);
    expect(steps).toBeLessThan(300);
    expect(rafQueue.size).toBe(0);
    expect(vi.getTimerCount()).toBe(0);
    controller.stop();
  });

  it('皮肤里没有滚动的数字时，每一秒只醒一次', () => {
    vi.useFakeTimers();
    vi.setSystemTime(1000);
    mockRaf();
    const { controller } = setup({ running: true, studiedAt: 1000 });
    const seen: number[] = [];
    controller.subscribe((frame) => {
      seen.push(frame.learnedShown);
    });
    controller.setRolling(false);
    controller.start();
    flushOneRaf();
    for (let second = 0; second < 3; second++) {
      expect(rafQueue.size).toBe(0);
      vi.advanceTimersByTime(1000);
      flushOneRaf();
    }
    expect(seen).toEqual([3180, 3181, 3182, 3183]);
    controller.stop();
  });

  it('窗口隐藏时停掉所有 rAF 与定时器，恢复可见时直接对齐当前整秒', () => {
    vi.useFakeTimers();
    vi.setSystemTime(1000);
    mockRaf();
    const { controller } = setup({ running: true, studiedSeconds: 100, studiedAt: 1000 });
    const seen: number[] = [];
    controller.subscribe((frame) => {
      seen.push(frame.learnedShown);
    });
    controller.start();
    flushOneRaf();
    vi.advanceTimersByTime(1000);
    expect(rafQueue.size).toBe(1);

    // 走秒途中隐藏到托盘：彻底停止调度
    controller.setVisible(false);
    expect(rafQueue.size).toBe(0);
    expect(vi.getTimerCount()).toBe(0);

    // 后台过了 1 小时后恢复显示：首帧直接到 3700，不从 100 慢慢滚
    vi.advanceTimersByTime(3599 * 1000);
    controller.setVisible(true);
    expect(rafQueue.size).toBe(1);
    flushOneRaf();
    expect(seen.at(-1)).toBe(3700);
    controller.stop();
  });

  it('订阅者返回 true 时继续推进 rAF，返回 false 后停止', () => {
    vi.useFakeTimers();
    vi.setSystemTime(1000);
    mockRaf();
    const { controller } = setup({ running: false, studiedAt: 1000 });
    let animating = true;
    controller.subscribe(() => animating);
    controller.start();
    flushOneRaf();
    expect(rafQueue.size).toBe(1);
    animating = false;
    flushOneRaf();
    expect(rafQueue.size).toBe(0);
    controller.stop();
  });
});

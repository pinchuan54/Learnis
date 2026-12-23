import { afterEach, describe, expect, it, vi } from 'vitest';
import { SAMPLE_MS } from '../../../skin/change';
import { DAMPED_WHEEL, type FeelPreset, tickOmega } from '../feel/preset';
import { springStep } from '../feel/spring';
import { DialController, type DialFrame, type DialServerState } from './controller';

const FRAME = 1000 / 120;
const server: DialServerState = {
  planId: 7,
  targetSeconds: 7500,
  display: 'countUp',
  running: true,
  studiedSeconds: 3180,
  studiedAt: 0,
  dayStartMs: -15 * 3600 * 1000,
};

function setup(overrides: Partial<DialServerState> = {}, preset: FeelPreset = DAMPED_WHEEL) {
  const calls: string[] = [];
  const controller = new DialController(
    {
      addCorrection: async (planId, seconds, heldMs) =>
        calls.push(`correction ${planId} ${seconds} ${heldMs}`),
      refresh: async () => calls.push('refresh'),
      onError: (error) => {
        throw error;
      },
    },
    preset,
  );
  controller.setServer({ ...server, ...overrides });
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
  it('按住时表停住、不发请求，松手时一次记下修正和按住了多久，接着计时', async () => {
    const { controller, calls } = setup();
    controller.tick(1000);
    controller.grab('digital', 'minute', 60, 1000);
    // 按住期间计时停住
    expect(controller.learnedAt(5000)).toBeCloseTo(3181, 5);
    await flush();
    expect(calls).toEqual([]);
    const t = dragMinutes(controller, 2.4, 400, 1000);
    // 帧数据带着计划和拖动中的已学，顶部胶囊跟着走；界面仍当作在计时
    const frame = controller.tick(t);
    expect(frame?.running).toBe(true);
    expect(frame?.planId).toBe(7);
    expect((frame?.learnedLive ?? 0) + (frame?.offset ?? 0)).toBeGreaterThan(3181 + 60);
    // 停住一会儿再松手：顺着方向落到 +3 分钟
    controller.release(t + 300);
    expect(controller.learnedAt(t + 300)).toBeCloseTo(3181 + 180, 5);
    // 松手后接着计时
    expect(controller.learnedAt(t + 1300)).toBeCloseTo(3181 + 180 + 1, 5);
    await flush();
    await flush();
    expect(calls).toEqual([`correction 7 180 ${Math.round(t + 300 - 1000)}`, 'refresh']);
  });

  it('只按一下不拖，也要记下按住了多久', async () => {
    const { controller, calls } = setup();
    controller.grab('digital', 'minute', 60, 1000);
    controller.release(1250);
    expect(controller.learnedAt(2250)).toBeCloseTo(3182, 5);
    await flush();
    expect(calls).toEqual(['correction 7 0 250', 'refresh']);
  });

  it('按住时在别处暂停了：界面跟着停，松手后不重新开始', async () => {
    const { controller, calls } = setup();
    controller.grab('digital', 'minute', 60, 1000);
    controller.setServer({ ...server, running: false, studiedSeconds: 3182, studiedAt: 2000 });
    expect(controller.tick(2000)?.running).toBe(false);
    controller.release(3000);
    expect(controller.tick(3000)?.running).toBe(false);
    expect(controller.learnedAt(9000)).toBe(controller.learnedAt(3000));
    await flush();
    expect(calls).toEqual([]);
  });

  it('按住时换了计划，按住的时间不记到新计划上', async () => {
    const { controller, calls } = setup();
    controller.grab('digital', 'minute', 60, 1000);
    controller.setServer({ ...server, planId: 8, running: false });
    controller.release(3000);
    await flush();
    expect(calls).toEqual([]);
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
    expect(calls).toEqual(['correction 7 -180 0', 'refresh']);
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
      'correction 7 5 0',
      'correction 7 60 0',
      'correction 7 -65 0',
      'refresh',
    ]);
  });

  /** 按住 1 秒拖 +3 分钟，松手 2 秒后再按住 0.5 秒拖 +1 分钟 */
  function dragTwice(controller: DialController) {
    controller.tick(0);
    controller.grab('digital', 'minute', 60, 0);
    dragMinutes(controller, 2.4, 400, 0);
    controller.release(1000);
    controller.tick(1000);
    for (let t = 1000; t < 3000; t += 10) controller.tick(t);
    controller.grab('digital', 'minute', 60, 3000);
    controller.drag(50, 3100);
    controller.release(3500);
  }

  it('撤销整轮连按住的时间一起还，数字、指针当时不跳，最后像没拖过一样', async () => {
    vi.useFakeTimers({ toFake: ['Date'] });
    const { controller, calls } = setup({ studiedAt: 0 });
    dragTwice(controller);
    for (let t = 3500; t <= 4500; t += 10) controller.tick(t);
    vi.setSystemTime(4500);
    const before = controller.tick(4500)!;
    controller.undo();
    const after = controller.tick(4500)!;
    expect(after.learnedLive + after.offset).toBeCloseTo(before.learnedLive + before.offset, 5);
    expect(after.learnedShown + after.offset).toBeCloseTo(before.learnedShown + before.offset, 5);
    // 仍按分钟那一栏滚，秒不跟着转几百格
    expect(after.unit).toBe(60);

    // 一路往回滑，没有哪一帧突然跳
    let last = after.learnedLive + after.offset;
    for (let t = 4508; t <= 8500; t += 8) {
      const { learnedLive, offset } = controller.tick(t)!;
      expect(Math.abs(learnedLive + offset - last)).toBeLessThan(6);
      last = learnedLive + offset;
    }
    expect(last).toBeCloseTo(3180 + 8.5, 1);
    vi.useRealTimers();
    await flush();
    await flush();
    const seconds = calls.map((call) => Number(call.split(' ')[2]));
    expect(calls.slice(-2)).toEqual([`correction 7 ${-seconds[0] - seconds[1]} -1500`, 'refresh']);
  });

  it('撤销前已经暂停：只退修正', async () => {
    const { controller, calls } = setup({ studiedAt: 0 });
    dragTwice(controller);
    controller.setServer({ ...server, running: false, studiedAt: 4000 });
    controller.undo();
    await flush();
    await flush();
    expect(calls.at(-2)).toMatch(/^correction 7 -\d+ 0$/);
  });

  it('上一轮按住的时间不会在下一轮撤销时还回来', async () => {
    const { controller, calls } = setup({ studiedAt: 0 });
    dragTwice(controller);
    for (let t = 3500; t <= 12000; t += 50) controller.tick(t);
    controller.nudge('digital', 'minute', 60, 1, 12000);
    controller.undo();
    await flush();
    await flush();
    expect(calls.at(-2)).toBe('correction 7 -60 0');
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
    for (const [, cb] of entries) cb(nowMs ?? performance.now());
  }

  /** 按 60 帧推进 ms 毫秒，返回途中画的每一帧 */
  function play(controller: DialController, ms: number) {
    const frames: DialFrame[] = [];
    const leave = controller.subscribe((frame) => void frames.push(frame));
    for (let passed = 0; passed < ms; passed += 16) {
      flushOneRaf();
      vi.advanceTimersByTime(16);
    }
    leave();
    return frames;
  }

  /** 屏幕每 16 毫秒刷新一次，每次看到数字滚到哪：最近画的那一帧，或者浏览器接着播到的位置 */
  function seen(frames: DialFrame[]) {
    const values: number[] = [];
    let last = frames[0];
    for (let t = last.t; t <= frames.at(-1)!.t; t += SAMPLE_MS) {
      last = frames.find((frame) => frame.t === t) ?? last;
      const { learnedShown, ahead = [learnedShown] } = last;
      values.push(ahead[Math.min(ahead.length - 1, (t - last.t) / SAMPLE_MS)]);
    }
    return values;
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

  it.each([
    ['数字一直在滚', DAMPED_WHEEL.tickMs],
    ['滚一下就停', 250],
  ])('走秒时一秒只画几帧，每一刻的位置和逐帧算的一样：%s', (_, tickMs) => {
    vi.useFakeTimers();
    vi.setSystemTime(1000);
    mockRaf();
    const preset = { ...DAMPED_WHEEL, tickMs };
    const { controller } = setup({ studiedSeconds: 100, studiedAt: 1000 }, preset);
    controller.start();
    const frames = play(controller, 6000);
    expect(frames.length).toBeLessThan(6 * 8);

    const values = seen(frames);
    expect(values.length).toBeGreaterThan(300);
    let [value, vel] = [100, 0];
    values.forEach((shown, i) => {
      expect(shown).toBeCloseTo(value, 3);
      for (let ms = i * SAMPLE_MS; ms < (i + 1) * SAMPLE_MS; ms++) {
        const target = 100 + Math.floor(ms / 1000);
        const [x, v] = springStep(value - target, vel, tickOmega(preset), 0.001);
        [value, vel] = [target + x, v];
      }
    });
    controller.stop();
  });

  it('正好跨过一秒时按下，数字照样滚过去', () => {
    vi.useFakeTimers();
    vi.setSystemTime(1000);
    mockRaf();
    const { controller } = setup({ studiedSeconds: 100, studiedAt: 1000 });
    controller.start();
    flushOneRaf();
    vi.advanceTimersByTime(1000);
    controller.grab('digital', 'minute', 60, Date.now());
    const values = seen(play(controller, 400));
    expect(values[0]).toBeLessThan(100.01);
    expect(values.at(-1)).toBeGreaterThan(100.3);
    expect(values.at(-1)).toBeLessThan(100.5);
    controller.stop();
  });

  it('暂停后滚完就不再醒', () => {
    vi.useFakeTimers();
    vi.setSystemTime(1000);
    mockRaf();
    const { controller } = setup({ studiedSeconds: 100, studiedAt: 1000 });
    controller.start();
    play(controller, 1100);
    controller.setServer({
      planId: 7,
      targetSeconds: 7500,
      display: 'countUp',
      running: false,
      studiedSeconds: 101,
      studiedAt: Date.now(),
      dayStartMs: -15 * 3600 * 1000,
    });
    const frames = play(controller, 6000);
    expect(frames.length).toBeLessThan(12);
    expect(frames.at(-1)!.learnedShown).toBe(101);
    expect(rafQueue.size).toBe(0);
    expect(vi.getTimerCount()).toBe(0);
    controller.stop();
  });

  it('停了很久再开始，数字从原来的地方接着滚，不往回跳', () => {
    vi.useFakeTimers();
    vi.setSystemTime(1000);
    mockRaf();
    const paused = { running: false, studiedSeconds: 100, studiedAt: 1000 };
    const { controller } = setup(paused);
    controller.start();
    play(controller, 10000);
    controller.setServer({
      planId: 7,
      targetSeconds: 7500,
      display: 'countUp',
      running: true,
      studiedSeconds: 100,
      studiedAt: Date.now(),
      dayStartMs: -15 * 3600 * 1000,
    });
    const values = seen(play(controller, 3000));
    expect(values[0]).toBe(100);
    expect(values).toEqual([...values].sort((a, b) => a - b));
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

  it('窗口隐藏时给最后一帧，画面自己在走的也停下；看不见时不再给', () => {
    vi.useFakeTimers();
    vi.setSystemTime(1000);
    mockRaf();
    const { controller } = setup({ running: true, studiedAt: 1000 });
    const seen: boolean[] = [];
    controller.subscribe(({ visible }) => {
      seen.push(visible);
    });
    controller.start();
    flushOneRaf();
    controller.setVisible(false);
    controller.setServer({ ...server, studiedAt: 2000 });
    vi.advanceTimersByTime(5000);
    expect([seen, rafQueue.size]).toEqual([[true, false], 0]);
    controller.setVisible(true);
    flushOneRaf();
    expect(seen).toEqual([true, false, true]);
    controller.stop();
  });

  it('按着时窗口被藏起来，当作松手：接着计时，不再算在拖', async () => {
    vi.useFakeTimers({ toFake: ['Date'] });
    const { controller, calls } = setup({ studiedAt: Date.now() });
    const modes: string[] = [];
    controller.subscribe(({ mode }) => {
      modes.push(mode);
    });
    controller.grab('digital', 'minute', 60, Date.now());
    controller.tick(Date.now());
    vi.advanceTimersByTime(800);
    controller.setVisible(false);
    expect(modes[0]).toBe('drag');
    expect(modes.at(-1)).not.toBe('drag');
    await flush();
    await flush();
    expect(calls).toEqual(['correction 7 0 800', 'refresh']);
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

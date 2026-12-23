/**
 * 假时钟：产品读到的时间、定时器、动画帧、动画进度都由 play 推进，和真实时间、机器快慢无关。
 * 导入时就换掉浏览器的接口，所以要在产品脚本之前运行。
 */

/** 页面从这一刻打开：2026 年 12 月 22 日（周二）北京时间 15:30 */
export const EPOCH = Date.UTC(2026, 11, 22, 7, 30);
/** 有动画帧在等时一步走多久（毫秒）：物理秒表的循环一直在跑，不能等它停 */
const FRAME = 50;

const realFrame = window.requestAnimationFrame.bind(window);
const realTimeout = window.setTimeout.bind(window);

/** 从打开页面算起的毫秒 */
let now = 0;
let lastId = 0;
const timers = new Map<number, { at: number; every: number; run: () => void }>();
const frames = new Map<number, FrameRequestCallback>();
/** 每个动画从哪一刻开始播 */
const started = new Map<Animation, number>();

const addTimer =
  (repeat: boolean) =>
  (run: (...args: unknown[]) => void, delay = 0, ...args: unknown[]) => {
    const wait = Math.max(delay, repeat ? 1 : 0);
    timers.set(++lastId, { at: now + wait, every: repeat ? wait : 0, run: () => run(...args) });
    return lastId;
  };

performance.now = () => now;
Date.now = () => EPOCH + now;
Object.assign(window, {
  Date: new Proxy(Date, {
    construct: (real, args) => Reflect.construct(real, args.length ? args : [Date.now()]),
  }),
  setTimeout: addTimer(false),
  setInterval: addTimer(true),
  clearTimeout: (id: number) => timers.delete(id),
  clearInterval: (id: number) => timers.delete(id),
  requestAnimationFrame: (run: FrameRequestCallback) => {
    frames.set(++lastId, run);
    return lastId;
  },
  cancelAnimationFrame: (id: number) => frames.delete(id),
});

/** 到点的定时器按先后跑一遍，返回跑了几个 */
function runTimers() {
  const due = [...timers].filter(([, timer]) => timer.at <= now);
  due.sort(([, a], [, b]) => a.at - b.at);
  for (const [id, timer] of due) {
    if (!timers.has(id)) continue; // 被前面的取消了
    if (timer.every) timer.at += timer.every;
    else timers.delete(id);
    timer.run();
  }
  return due.length;
}

const endOf = (animation: Animation) => Number(animation.effect?.getComputedTiming().endTime);

/** 把所有动画、过渡按在假时钟的位置上，到头的收尾，返回新开始和收尾的个数 */
function syncAnimations() {
  let changes = 0;
  const all = document.getAnimations();
  // 元素拿掉了，上面的动画永远播不完，不能再等它
  for (const animation of started.keys()) if (!all.includes(animation)) started.delete(animation);
  for (const animation of all) {
    // 产品自己按着不放的（悬浮窗的出现动画等窗口显示）还没开始，不算
    if (animation.playState === 'running' && !started.has(animation)) {
      started.set(animation, now);
      changes++;
    }
    const start = started.get(animation);
    if (start === undefined || animation.playState === 'finished') continue;
    if (now - start < endOf(animation)) {
      animation.pause();
      animation.currentTime = now - start;
    } else {
      animation.finish();
      changes++;
    }
  }
  return changes;
}

/** 页面画出内容了没有。数据还没回来时是空的，这时走时钟，动画从哪一刻开始就看机器快慢了 */
const drawn = () => document.getElementById('root')?.hasChildNodes();

/** 做完这一刻该发生的事。React 渲染、尺寸观察、动画结束的回调都要靠真实的帧推动，连着两帧没有新动静才算完 */
async function settle() {
  for (let idle = 0; idle < 2;) {
    idle = runTimers() + syncAnimations() || !drawn() ? 0 : idle + 1;
    await new Promise((done) => realFrame(() => realTimeout(done)));
  }
}

/** 走到第 until 毫秒：中间每个定时器到点、每个动画结束的时刻都停下来处理 */
export async function play(until: number) {
  await settle();
  while (now < until) {
    const ends = [...started]
      .filter(([animation]) => animation.playState === 'paused')
      .map(([animation, start]) => start + endOf(animation));
    const due = [...timers.values()].map((timer) => timer.at);
    now = Math.min(until, ...ends, ...due, frames.size ? now + FRAME : Infinity);
    for (const [id, run] of [...frames]) if (frames.delete(id)) run(now);
    await settle();
  }
}

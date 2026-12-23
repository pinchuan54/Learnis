import type { TimerDisplay } from '../../../api/types';
import { readout } from '../../../lib/readout';
import { SAMPLE_MS } from '../../../skin/change';
import { type Bounds, type EngineMode, FeelEngine } from '../feel/engine';
import { DAMPED_WHEEL, type DialUnit, type FeelPreset, tickOmega } from '../feel/preset';
import { roundToward, springStep } from '../feel/spring';

/** 服务端给的计时器数据（来自计时状态和当天详情） */
export interface DialServerState {
  planId: number | null;
  /** 今天目标（秒），没有目标为 0 */
  targetSeconds: number;
  display: TimerDisplay;
  /** 这个计划是否正在计时 */
  running: boolean;
  /** 截至 studiedAt 的今天已学（秒，已含手动修正） */
  studiedSeconds: number;
  studiedAt: number;
  /** 今天 0 点（毫秒），用来算今天已经过去多久 */
  dayStartMs: number;
}

/** 徽标：这一轮调整的合计 */
export interface BadgeState {
  visible: boolean;
  /** 在哪个皮肤上调的 */
  owner: string;
  /** 这一轮的合计（秒，已学方向），撤销后为 0 */
  sum: number;
  canUndo: boolean;
}

/** 每帧交给各个表去画的数据 */
export interface DialFrame {
  t: number;
  planId: number | null;
  /** 实际采用的显示方式：没有目标时倒计时退回正计时 */
  display: TimerDisplay;
  targetSeconds: number;
  /** 在计时。按住时表停住，仍算在计时 */
  running: boolean;
  /** 带走秒动画的已保存已学（滚动的数字用） */
  learnedShown: number;
  /** 只剩走秒在滚时，从现在起每 SAMPLE_MS 毫秒 learnedShown 是多少，到换字为止：交给浏览器播，途中不逐帧通知 */
  ahead?: number[];
  /** 连续的已保存已学（指针用） */
  learnedLive: number;
  /** 显示上比已保存的多出来的秒数（已学方向） */
  offset: number;
  mode: EngineMode;
  unit: DialUnit;
  /** 正在操作哪个皮肤、哪个部件（用来高亮、决定徽标出现在哪） */
  owner: string | null;
  part: string | null;
  /** 刚撞到的边界：-1 下限 / 1 上限 / 0 没有 */
  limit: number;
  badge: BadgeState;
  /** 窗口看得见。看不见时给最后一帧，画面自己在走的也停下 */
  visible: boolean;
}

/** 订阅者返回 true 表示仍有本地过渡动画未结束，需要继续按帧推进 */
type Listener = (frame: DialFrame) => boolean | void;

/** 控制器要调用的后端接口 */
export interface DialApi {
  /** 记一笔修正（秒），和计时中按住了多久（毫秒，不算学习）；撤销时都是相反数 */
  addCorrection: (planId: number, seconds: number, heldMs: number) => Promise<unknown>;
  /** 一批请求都完成后刷新数据 */
  refresh: () => Promise<unknown>;
  /** 请求失败时的处理，也可以之后用 setErrorHandler 设置 */
  onError?: (error: unknown) => void;
}

/** 一轮调整：停手约 5 秒没再碰就结束 */
const SESSION_MS = 5000;
/** 交给浏览器播的，播完前这么久醒来，换字前后那几帧自己画，才接得上 */
const EARLY_MS = 32;
/** 撤销时还回来的按住时间加得多快（弹簧系数），和数字滑回去差不多同时到 */
const REPAY_OMEGA = 5;

const whole = (seconds: number) => Math.floor(seconds + 1e-6);

/**
 * 计时器拖动的控制器（与 React 无关）。
 *
 * 显示不直接用服务端数据，而是本地时钟模型：已学 = base + (计时中 ? 现在 − baseAt : 0)。
 * 拖动、滚轮、撤销都先在本地生效，再按顺序把请求发给后端；手感引擎静止且没有未完成的请求时，
 * 才用服务端数据重新校准，避免数字跳回去。
 */
export class DialController {
  readonly engine: FeelEngine;
  private server: DialServerState | null = null;
  private serverDirty = false;
  private base = 0;
  private baseAt = 0;
  private running = false;
  /** 正按着，按下时在计时 */
  private wasRunning = false;
  /** 撤销时还回来的按住时间（秒）：从 at 起慢慢加上，不一下子跳过去 */
  private owed = { seconds: 0, at: 0 };
  private sign = 1;
  private pending = 0;
  private queue: Promise<unknown> = Promise.resolve();
  /** 滚动的数字在 at 这一刻走到哪、多快 */
  private shown = { value: 0, vel: 0, at: 0 };
  private session = {
    total: 0,
    /** 计时中按住了多久（毫秒） */
    held: 0,
    touched: false,
    undone: false,
    lastAt: -Infinity,
    owner: '',
  };
  private owner: string | null = null;
  private part: string | null = null;
  private listeners = new Set<Listener>();
  private raf = 0;
  private wakeTimer: ReturnType<typeof setTimeout> | null = null;
  private started = false;
  private visible = true;
  private rolling = true;
  private subscriberAnimating = false;

  private readonly api: DialApi;
  private errorHandler: ((error: unknown) => void) | null = null;

  constructor(api: DialApi, preset: FeelPreset = DAMPED_WHEEL) {
    this.api = api;
    this.engine = new FeelEngine(preset);
  }

  /** 请求失败时怎么提示（界面层设置，例如弹出错误提示） */
  setErrorHandler(handler: (error: unknown) => void): void {
    this.errorHandler = handler;
  }

  // ---------- 数据 ----------

  /** 服务端数据变化时调用；只在静止且没有未完成请求时才拿来校准 */
  setServer(state: DialServerState): void {
    const planChanged = this.server?.planId !== state.planId;
    this.server = state;
    this.serverDirty = true;
    // 换了计划、按住时在别处暂停了：松手后不接着走，撤销时也没有时间可还
    if (planChanged || !state.running) {
      this.wasRunning = false;
      this.session.held = 0;
    }
    if (planChanged) {
      this.session = {
        ...this.session,
        total: 0,
        touched: false,
        undone: false,
        lastAt: -Infinity,
      };
      this.applyServer(true);
    }
    this.wake();
  }

  private applyServer(jump: boolean): void {
    const s = this.server;
    if (!s) return;
    this.base = s.studiedSeconds;
    this.baseAt = s.studiedAt;
    this.running = s.running;
    this.owed.seconds = 0;
    this.serverDirty = false;
    if (jump) this.shown = this.still(Date.now());
  }

  /** 滚动的数字停在 t 这一刻的整秒上 */
  private still(t: number) {
    return { value: whole(this.learnedAt(t)), vel: 0, at: t };
  }

  /** 本地时钟模型下的今天已学（秒） */
  learnedAt(t: number): number {
    return this.savedAt(t) - this.owedAt(t);
  }

  private savedAt(t: number): number {
    return this.base + (this.running ? Math.max(0, (t - this.baseAt) / 1000) : 0);
  }

  private owedAt(t: number): number {
    const { seconds, at } = this.owed;
    return springStep(seconds, 0, REPAY_OMEGA, Math.max(0, t - at) / 1000)[0];
  }

  /** 显示上的今天已学（含正在拨动的部分） */
  displayedLearned(t: number): number {
    return this.learnedAt(t) + this.engine.offset;
  }

  private bounds(t: number): Bounds {
    const total = this.learnedAt(t);
    const elapsed = this.server ? (t - this.server.dayStartMs) / 1000 : Infinity;
    return { lo: -total, hi: Math.max(0, elapsed - total) };
  }

  /** 表上现在的读数（含正在拨动的部分） */
  private readout(t: number) {
    const { display = 'countUp', targetSeconds = 0 } = this.server ?? {};
    return readout(display, targetSeconds, this.displayedLearned(t));
  }

  /** 按顺序执行请求：开始、暂停、修正必须一个接一个，顺序不能颠倒 */
  run(op: () => Promise<unknown>): Promise<void> {
    this.pending += 1;
    const next = this.queue
      .then(op)
      .catch((error: unknown) => (this.errorHandler ?? this.api.onError)?.(error))
      .finally(async () => {
        this.pending -= 1;
        if (this.pending === 0) {
          try {
            await this.api.refresh();
          } finally {
            this.serverDirty = true;
            this.wake();
          }
        }
      });
    this.queue = next;
    return next.then(() => undefined);
  }

  // ---------- 操作 ----------

  /**
   * 按住某个部件开始拖：正在计时就让表停住（调整用掉的时间不计入）。后端照常在计时，
   * 松手时才告诉它按住了多久，所以一次计时不会断成几条，「暂停」按钮和顶部计时胶囊也保持原样。
   */
  grab(owner: string, part: string, unit: DialUnit, t: number): void {
    const planId = this.server?.planId;
    if (planId == null) return;
    if (this.engine.mode !== 'drag') {
      this.wasRunning = this.running;
      if (this.running) {
        this.shown = this.rolled(t);
        this.base = this.savedAt(t);
        this.baseAt = t;
        this.running = false;
      }
    }
    this.owner = owner;
    this.part = part;
    this.session.owner = owner;
    this.sign = this.readout(t).dir;
    this.engine.grab(unit, t);
    this.wake();
  }

  /** 拖动：seconds 是表上的数变化了多少（往上为正） */
  drag(seconds: number, t: number): void {
    this.engine.dragBy(seconds * this.sign, t, this.bounds(t));
    this.wake();
  }

  /** 松手：落点当场记成修正；按住前在计时的话马上接着走 */
  release(t: number): void {
    if (this.engine.mode !== 'drag') return;
    const landing = this.engine.release(t, this.bounds(t));
    this.land(landing, t);
    let held = 0;
    if (this.wasRunning) {
      held = Math.max(0, Math.round(t - this.baseAt));
      this.wasRunning = false;
      this.running = true;
      this.baseAt = t;
      this.session.held += held;
    }
    const planId = this.server?.planId;
    if (planId != null && (landing !== 0 || held !== 0)) {
      void this.run(() => this.api.addCorrection(planId, landing, held));
    }
    this.wake();
  }

  /** 滚轮、方向键：表上的数加减 steps 格（计时不停） */
  nudge(owner: string, part: string, unit: DialUnit, steps: number, t: number): void {
    const s = this.server;
    if (!s || s.planId == null || this.engine.mode === 'drag') return;
    const landing = this.engine.nudge(unit, steps * this.readout(t).dir, t, this.bounds(t));
    this.owner = owner;
    this.part = part;
    this.session.owner = owner;
    if (landing === 0) {
      this.wake();
      return;
    }
    this.land(landing, t);
    const planId = s.planId;
    void this.run(() => this.api.addCorrection(planId, landing, 0));
    this.wake();
  }

  /** 撤销这一轮，像没拖过一样：修正和按住的时间都退回去，数字从现在的位置平滑滑回去（计时不停） */
  undo(): void {
    const s = this.server;
    const { total, held } = this.session;
    if (!s || s.planId == null || total === 0 || this.engine.mode === 'drag') return;
    const t = Date.now();
    this.owed = { seconds: this.owedAt(t) + held / 1000, at: t };
    this.base += held / 1000 - total;
    this.shown.value -= total;
    this.engine.rewind(total);
    this.owner = null;
    this.part = null;
    this.session.total = 0;
    this.session.held = 0;
    this.session.undone = true;
    this.session.lastAt = t;
    const planId = s.planId;
    void this.run(() => this.api.addCorrection(planId, -total, -held));
    this.wake();
  }

  private land(landing: number, t: number): void {
    this.session.touched = true;
    this.session.undone = false;
    this.session.lastAt = t;
    if (landing === 0) return;
    this.base += landing;
    this.shown.value += landing;
    this.session.total += landing;
  }

  // ---------- 按需推进 ----------

  subscribe(listener: Listener): () => void {
    this.listeners.add(listener);
    this.wake();
    return () => this.listeners.delete(listener);
  }

  /** 窗口隐藏时正按着的当作松手，给完最后一帧就不再推进；重新可见时跳到当前整秒并唤醒 */
  setVisible(visible: boolean): void {
    if (this.visible === visible) return;
    this.visible = visible;
    const t = Date.now();
    if (visible) {
      this.shown = this.still(t);
      this.wake();
      return;
    }
    this.release(t);
    this.tick(t);
    this.cancelScheduled();
  }

  /** 皮肤里有没有一位一位滚动的数字。没有的话走秒直接跳到整秒，不用为滚动逐帧推进 */
  setRolling(rolling: boolean): void {
    this.rolling = rolling;
    this.wake();
  }

  start(): void {
    if (this.started) return;
    this.started = true;
    this.wake();
  }

  stop(): void {
    this.started = false;
    this.cancelScheduled();
  }

  private cancelScheduled(): void {
    if (this.raf) {
      cancelAnimationFrame(this.raf);
      this.raf = 0;
    }
    if (this.wakeTimer !== null) {
      clearTimeout(this.wakeTimer);
      this.wakeTimer = null;
    }
  }

  private wake(): void {
    if (!this.started || !this.visible || this.raf) return;
    if (this.wakeTimer !== null) {
      clearTimeout(this.wakeTimer);
      this.wakeTimer = null;
    }
    this.raf = requestAnimationFrame(this.runFrame);
  }

  private runFrame = (at: number): void => {
    this.raf = 0;
    if (!this.started || !this.visible) return;
    // 走秒按这一帧的时刻算，不按脚本跑到这里的时刻：机器忙时后者忽早忽晚，滚起来会抖
    const late = this.engine.mode === 'idle' ? performance.now() - at : 0;
    const frame = this.tick(Date.now() - late);
    if (frame) this.schedule(frame);
  };

  private schedule({ t, mode, learnedLive: live, learnedShown, ahead }: DialFrame): void {
    if (!this.started || !this.visible) return;
    this.cancelScheduled();
    const rolling = learnedShown !== whole(live);
    if (mode !== 'idle' || this.subscriberAnimating || (rolling && !ahead)) {
      this.raf = requestAnimationFrame(this.runFrame);
      return;
    }

    let nextDelay = ahead ? (ahead.length - 1) * SAMPLE_MS - EARLY_MS : Infinity;
    if (this.running) {
      const nextSecMs = Math.max(16, Math.ceil((whole(live) + 1 - live) * 1000));
      nextDelay = Math.min(nextDelay, nextSecMs);
    }
    if (this.session.touched || this.session.undone) {
      const linger = this.session.total === 0 ? 1200 : SESSION_MS;
      const badgeMs = Math.max(16, Math.ceil(this.session.lastAt + linger - t) + 16);
      nextDelay = Math.min(nextDelay, badgeMs);
    }
    if (this.engine.limit !== 0 && t - this.engine.limitAt < 1600) {
      const limitMs = Math.max(16, Math.ceil(this.engine.limitAt + 1600 - t) + 16);
      nextDelay = Math.min(nextDelay, limitMs);
    }

    if (Number.isFinite(nextDelay)) {
      this.wakeTimer = setTimeout(() => {
        this.wakeTimer = null;
        this.wake();
      }, nextDelay);
    }
  }

  /** 推进一帧并通知各个表（测试里可以直接调用） */
  tick(t: number): DialFrame | null {
    if (!this.server) return null;
    this.engine.step(t);
    this.shown = this.rolled(t);
    if (this.engine.mode === 'idle') {
      this.owner = null;
      this.part = null;
      if (this.serverDirty && this.pending === 0) {
        this.applyServer(false);
        this.shown = this.rolled(t);
      }
    }

    const frame: DialFrame = {
      t,
      planId: this.server.planId,
      display: this.readout(t).display,
      targetSeconds: this.server.targetSeconds,
      running: this.running || this.wasRunning,
      learnedShown: this.shown.value,
      ahead: this.foresee(t),
      learnedLive: this.learnedAt(t),
      offset: this.engine.offset,
      mode: this.engine.mode,
      unit: this.engine.unit,
      owner: this.owner,
      part: this.part,
      limit: t - this.engine.limitAt < 1600 ? this.engine.limit : 0,
      badge: this.badge(t),
      visible: this.visible,
    };
    let animating = false;
    for (const listener of this.listeners) {
      if (listener(frame) === true) animating = true;
    }
    this.subscriberAnimating = animating;
    return frame;
  }

  /** 走秒：滚动的数字用弹簧追着已保存的整秒，起步和停下都是柔和的。到 t 这一刻滚到哪，和多久画一帧无关 */
  private rolled(t: number) {
    const omega = tickOmega(this.engine.preset);
    if (!this.rolling || !Number.isFinite(omega)) return this.still(t);
    const { value, vel, at } = this.shown;
    const live = this.learnedAt(t);
    const target = whole(live);
    const dt = Math.max(0, t - at) / 1000;
    // 途中跨过了整秒：跨过之前追的是上一个整秒
    const crossed = whole(this.learnedAt(at)) < target;
    const since = crossed ? Math.min(dt, Math.max(0, live - target)) : dt;
    const [y, u] = springStep(value - target + 1, vel, omega, dt - since);
    const [x, v] = springStep(y - 1, u, omega, since);
    if (Math.abs(x) < 1e-4 && Math.abs(v) < 1e-3) return this.still(t);
    return { value: target + x, vel: v, at: t };
  }

  /** 只剩走秒在滚时，算出接下来一秒滚到哪，到下一次换字为止；太短的不给，照常一帧一帧画 */
  private foresee(t: number): number[] | undefined {
    const { value } = this.shown;
    if (this.engine.mode !== 'idle' || value === whole(this.learnedAt(t))) return undefined;
    const ahead = [value];
    for (let ms = SAMPLE_MS; ms <= 1000; ms += SAMPLE_MS) {
      const next = this.rolled(t + ms).value;
      if (Math.floor(next) !== Math.floor(value)) break;
      ahead.push(next);
    }
    return ahead.length * SAMPLE_MS > 2 * EARLY_MS ? ahead : undefined;
  }

  private badge(t: number): BadgeState {
    const session = this.session;
    const engine = this.engine;
    const dragging = engine.mode === 'drag';
    if (engine.mode !== 'idle') session.lastAt = t;
    const linger = session.total === 0 ? 1200 : SESSION_MS;
    if (engine.mode === 'idle' && t - session.lastAt > linger) {
      session.total = 0;
      session.held = 0;
      session.touched = false;
      session.undone = false;
    }
    if (dragging) session.undone = false;
    // 正在拖的那一下按那一栏取整，加上这一轮已经记下的
    const live = dragging ? roundToward(engine.hand / engine.unit, engine.dir) * engine.unit : 0;
    const sum = session.undone ? 0 : session.total + live;
    const visible = dragging
      ? session.touched || Math.abs(live) >= 0.5
      : session.touched || session.undone;
    return {
      visible,
      owner: session.owner,
      sum,
      canUndo: visible && !dragging && !session.undone && session.total !== 0,
    };
  }
}

import { mod } from '../../features/timer/feel/spring';

/** 一格的高度（像素）和角度（度），决定滚轮的圆弧 */
export const WHEEL_ITEM = 36;
export const WHEEL_STEP = 20;
export const WHEEL_RADIUS = WHEEL_ITEM / 2 / Math.tan((WHEEL_STEP / 2) * (Math.PI / 180));

/** 弹簧的衰减和频率（每秒） */
const DECAY = 15.3;
const FREQ = 22.6;
/** 拖出两端后的阻力 */
const RUBBER = 0.35;
/** 甩动顺势滑出的时间（毫秒）和最多滑几格 */
const GLIDE = 220;
const MAX_FLING = 12;
/** 停住超过这么久才松手，不算甩动（毫秒） */
const STILL = 80;

const clamp = (n: number, lo: number, hi: number) => Math.min(Math.max(n, lo), hi);

/**
 * 滚轮的运动：pos 是画面上的位置，target 是停下的位置（循环的滚轮可以转出范围，实际的数用 value 取）。
 * 滚动、拖动、点数字都只改 target，画面由 step 逐帧跟上去。时间都是毫秒。
 */
export class WheelModel {
  pos: number;
  target: number;
  private vel = 0;
  private drag: { from: number; moved: number; vel: number; at: number } | null = null;

  readonly count: number;
  readonly loop: boolean;

  constructor(count: number, loop: boolean, value: number) {
    this.count = count;
    this.loop = loop;
    this.pos = this.target = value;
  }

  get value(): number {
    return mod(this.target, this.count);
  }

  /** 不需要动画：按住时跟着手走，或已经停稳 */
  get settled(): boolean {
    return this.drag !== null || this.pos === this.target;
  }

  go(position: number): void {
    this.target = this.loop ? position : clamp(position, 0, this.count - 1);
  }

  /** 数从外面变了（打字、收回上限）：循环的走近的一边，太远就先跳近再滚过去 */
  moveTo(value: number): void {
    const half = Math.floor(this.count / 2);
    const diff = value - this.value;
    if (diff === 0) return;
    this.target += this.loop ? mod(diff + half, this.count) - half : diff;
    const gap = this.target - this.pos;
    if (Math.abs(gap) > MAX_FLING) this.pos = this.target - (Math.sign(gap) * MAX_FLING) / 2;
  }

  grab(t: number): void {
    this.vel = 0;
    this.drag = { from: this.pos, moved: 0, vel: 0, at: t };
  }

  /** 从按住算起，一共拖了 moved 格 */
  dragTo(moved: number, t: number): void {
    const { drag } = this;
    if (!drag) return;
    drag.vel = drag.vel * 0.4 + ((moved - drag.moved) / Math.max(1, t - drag.at)) * 0.6;
    drag.moved = moved;
    drag.at = t;
    const pos = drag.from + moved;
    const inside = this.loop ? pos : clamp(pos, 0, this.count - 1);
    this.pos = inside + (pos - inside) * RUBBER;
    this.go(Math.round(this.pos));
  }

  release(t: number): void {
    const { drag } = this;
    this.drag = null;
    if (!drag || drag.moved === 0) return;
    const fling = t - drag.at > STILL ? 0 : drag.vel * GLIDE;
    this.go(Math.round(this.pos + clamp(fling, -MAX_FLING, MAX_FLING)));
  }

  /** 推进 dt 毫秒：带阻尼的弹簧，按精确解算，手感和屏幕刷新率无关 */
  step(dt: number): void {
    if (this.settled) return;
    const s = dt / 1000;
    const x = this.pos - this.target;
    const k = (this.vel + DECAY * x) / FREQ;
    const e = Math.exp(-DECAY * s);
    const cos = Math.cos(FREQ * s);
    const sin = Math.sin(FREQ * s);
    const next = e * (x * cos + k * sin);
    this.vel = e * FREQ * (k * cos - x * sin) - DECAY * next;
    const still = Math.abs(next) < 0.004 && Math.abs(this.vel) < 0.1;
    this.pos = still ? this.target : this.target + next;
    if (still) this.vel = 0;
  }
}

/** 慢慢停住、慢慢动起来各用多久（秒） */
const RAMP = 0.45;

/**
 * 循环动画走的钟，单位是今天已学的秒数。暂停像唱片机断电，慢慢停住；开始时同样慢慢动起来。
 * now 是现在几点（秒），从哪算起都行
 */
export class Flow {
  private base = 0;
  private at = 0;
  private from = 0;
  private to = 0;

  private part(now: number) {
    return Math.min((now - this.at) / RAMP, 1);
  }

  /** 现在走多快，1 是正常 */
  rate(now: number) {
    const t = this.part(now);
    return this.from + (this.to - this.from) * t * t * (3 - 2 * t);
  }

  seconds(now: number) {
    const t = this.part(now);
    const ramp = this.from * t + (this.to - this.from) * (t ** 3 - t ** 4 / 2);
    return this.base + ramp * RAMP + this.to * Math.max(0, now - this.at - RAMP);
  }

  run(on: boolean, now: number) {
    [this.base, this.from] = [this.seconds(now), this.rate(now)];
    [this.to, this.at] = [Number(on), now];
  }

  /** 直接到某个时刻，不慢慢来 */
  jump(seconds: number, on: boolean, now: number) {
    [this.base, this.from, this.to, this.at] = [seconds, Number(on), Number(on), now];
  }
}

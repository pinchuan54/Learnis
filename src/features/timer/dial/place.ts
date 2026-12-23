import { mod } from '../../../lib/math';
import { readout } from '../../../lib/readout';
import { PERIOD, type Period } from '../../../skin/model';
import type { Rolling } from '../../../skin/change';
import type { DialFrame } from './controller';
import { DIGIT_REELS, reelPositions } from './reels';

/** 这一刻指针和数字各走到哪 */
export interface Place {
  /** 走到一圈的几成 */
  turns: Record<Period, number>;
  /** 时、分、秒的六位各滚到哪 */
  reels: number[];
}

export function placeOf(frame: DialFrame): Place {
  const { display, targetSeconds, learnedLive, learnedShown, offset, mode, unit } = frame;
  const hands = readout(display, targetSeconds, learnedLive, offset);
  const seconds = Math.max(0, hands.seconds + hands.offset);
  const turn = (by: Period) => mod(seconds / PERIOD[by], 1);
  const digits = readout(display, targetSeconds, learnedShown, offset);
  return {
    turns: { minute: turn('minute'), hour: turn('hour'), halfday: turn('halfday') },
    reels: reelPositions(digits.seconds, digits.offset, mode === 'idle' ? 1 : unit),
  };
}

/** 切换正 / 倒计时用多久（秒）：指针 0.65 秒转到，数字像弹簧一样滚到 */
export const SWITCH = 0.9;
const HANDS = 0.65;
const SPRING = 13;

/** 切换正 / 倒计时的第 t 秒：指针、数字各自沿最短的方向从 from 走到 to */
export function between(from: Place, to: Place, t: number): Place {
  const near = (a: number, b: number, whole: number, left: number) =>
    mod(b + (mod(a - b + whole / 2, whole) - whole / 2) * left, whole);
  const hands = (1 - Math.min(1, t / HANDS)) ** 3;
  const digits = (1 + SPRING * t) * Math.exp(-SPRING * t);
  const turn = (by: Period) => near(from.turns[by], to.turns[by], 1, hands);
  return {
    turns: { minute: turn('minute'), hour: turn('hour'), halfday: turn('halfday') },
    reels: to.reels.map((pos, i) => near(from.reels[i], pos, DIGIT_REELS[i].base, digits)),
  };
}

/** 每一位正从哪个数往哪个数滚、滚了几成。track 是接下来各个时刻的 reels，途中不换字 */
export const rolling = (track: number[][]): Rolling[] =>
  track.at(-1)!.map((pos, i) => {
    const [whole, { base }] = [Math.floor(pos), DIGIT_REELS[i]];
    const at = track.map((reels) => mod(reels[i] - whole, base));
    return [String(whole % base), String((whole + 1) % base), at];
  });

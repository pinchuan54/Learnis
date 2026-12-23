import type { TimerDisplay } from '../api/types';
import type { Reading } from '../skin/format';
import { readout } from './readout';

/** 学过目标后最多加深到第几轮 */
const DEEPEST = 3;
/** 进度一格一格走，刚开始和快到头时至少留一丝 */
const STEPS = 400;
const SLIVER = 1e-4;

/** 今天的进度在哪：学过目标后按目标的时长一轮一轮从头算 */
function timeline(learned: number, target: number, countDown: boolean) {
  if (learned <= target)
    return { at: target && learned / target, drain: countDown, under: false, level: 0 };
  if (!target) return { at: 1, drain: false, under: false, level: 1 };
  const extra = learned - target;
  const round = Math.floor(extra / target);
  return {
    at: (extra % target) / target,
    drain: false,
    under: round > 0 || !countDown,
    level: Math.min(round + 1, DEEPEST),
  };
}

const stepped = (at: number) =>
  at <= 0 || at >= 1 ? at : Math.min(Math.max(Math.round(at * STEPS) / STEPS, SLIVER), 1 - SLIVER);

/**
 * 交给皮肤的读数，和后端给悬浮窗的（float/reading.rs）是同一套规则：主窗口拖动时每一帧都要，来不及问后端。
 * learned 是今天已学（秒，带小数）；color 给出第几轮用什么颜色，第 0 轮是还没学满
 */
export function readingOf(
  display: TimerDisplay,
  target: number,
  learned: number,
  running: boolean,
  color: (level: number) => string,
): Reading {
  const whole = Math.floor(learned);
  const { seconds, sign, dir, over, display: shown } = readout(display, target, whole);
  // 倒计时减到 0 的那一秒，数字还是 0，实际已经开始多学
  const heading = dir < 0 && whole < target ? -1 : 1;
  const { at, drain, under, level } = timeline(whole, target, shown === 'countDown');
  const two = (n: number) => String(n).padStart(2, '0');
  const [h, m] = [Math.floor(seconds / 3600), Math.floor((seconds % 3600) / 60)];
  const [hh, mm, ss] = [h, m, seconds % 60].map(two);
  return {
    texts: {
      clock: `${sign}${h > 0 ? `${h}:${mm}` : m}:${ss}`,
      hm: `${sign}${h}:${mm}`,
      hh,
      h: h > 0 ? String(h) : '',
      mm,
      ss,
      sign,
    },
    studied: learned,
    seconds: seconds + heading * (learned - whole),
    heading,
    dir: dir < 0 ? -1 : 1,
    progress: stepped(at),
    state: { running, over, drain, under, level },
    colors: { plan: color(0), accent: color(level), under: color(under ? level - 1 : 0) },
  };
}

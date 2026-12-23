import type { Session } from '../../api/types';
import { addDays, formatTimeOfDay, zonedTimeToMs } from '../../lib/dates';

/**
 * 表单里填的开始、结束 → 时刻和学了多少秒。结束早于开始，算第二天的。
 * was 是正在修改的记录：两个时间都没动就原样保留，连同不到 1 秒的零头和按住的时间；动了就以填的为准。
 */
export function sessionRange(
  date: string,
  start: string,
  end: string,
  timeZone: string,
  was?: Session | null,
) {
  const at = (time: string, key = date) => zonedTimeToMs(key, time, timeZone);
  const nextDay = at(end) < at(start);
  const same = (time: string, ms: number) => at(time) === at(formatTimeOfDay(ms, timeZone, true));
  if (was?.endAt && same(start, was.startAt) && same(end, was.endAt)) {
    const { startAt, endAt, heldMs } = was;
    return { startAt, endAt, nextDay, seconds: (endAt - startAt - heldMs) / 1000 };
  }
  // 只动了一头时，另一头的零头也留着，免得和紧挨着的记录重叠
  const keep = (ms: number, old = ms) => (Math.floor(old / 1000) * 1000 === ms ? old : ms);
  const startAt = keep(at(start), was?.startAt);
  const endAt = keep(at(end, nextDay ? addDays(date, 1) : date), was?.endAt ?? undefined);
  return { startAt, endAt, nextDay, seconds: (endAt - startAt) / 1000 };
}

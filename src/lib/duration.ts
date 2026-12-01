/** 分钟数拆成 [小时, 分钟] */
export function splitMinutes(total: number): [number, number] {
  return [Math.floor(total / 60), total % 60];
}

/** [小时, 分钟] 合成分钟数：分钟可以超过 59（自动进位），空着按 0 算 */
export function toMinutes([hours, minutes]: readonly (string | number)[]): number {
  return Number(hours) * 60 + Number(minutes);
}

/** 限制在 0 到上限之间 */
export function capMinutes(total: number, max: number): number {
  return Math.min(Math.max(total, 0), max);
}

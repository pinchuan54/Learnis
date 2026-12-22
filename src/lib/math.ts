/** 取模，结果总在 [0, n) 之间（负数也是） */
export function mod(a: number, n: number): number {
  return ((a % n) + n) % n;
}

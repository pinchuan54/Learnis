import { describe, expect, it } from 'vitest';
import type { Skin } from './format';
import { chosenSkin, optionsOf, skinsFor } from './skins';

describe('皮肤列表', () => {
  it('只列能用在那里的，按 order 排', () => {
    expect(skinsFor('main').slice(0, 2)).toEqual([
      { value: 'digital', label: '电子计时器' },
      { value: 'analog', label: '物理秒表' },
    ]);
    expect(skinsFor('float')[0]).toEqual({ value: 'minimal', label: '极简' });
  });

  it('没有这个皮肤、不能用在那里，就用第一个', () => {
    expect(chosenSkin('float', 'dial')).toBe('dial');
    expect(chosenSkin('float', 'analog')).toBe('minimal');
    expect(chosenSkin('main', '没有这个')).toBe('digital');
  });
});

describe('选项', () => {
  const skin = {
    options: {
      flow: {
        label: '',
        default: 'a',
        choices: [
          ['a', '甲'],
          ['b', '乙'],
        ],
      },
      pin: { label: '', default: false },
    },
  } as unknown as Skin;

  it.each([
    [{}, { flow: 'a', pin: false }],
    [
      { flow: 'b', pin: true, 别的皮肤的: 1 },
      { flow: 'b', pin: true },
    ],
    [
      { flow: '没有这个', pin: 'b' },
      { flow: 'a', pin: false },
    ],
  ])('存着 %o 时是 %o', (saved, now) => expect(optionsOf(skin, saved as never)).toEqual(now));
});

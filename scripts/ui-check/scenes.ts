/** 要截的画面，一行一个；加场景只加一行 */
import type { Settings } from '../../src/api/types';

export interface Scene {
  name: string;
  /** 页面地址：主窗口是 `/#/…`，悬浮窗是 `/float.html` */
  url: string;
  theme: 'light' | 'dark';
  /** 今天的计时：计时中（默认）/ 已超出目标 / 今天没有目标 / 暂停 */
  timer?: 'running' | 'over' | 'noTarget' | 'paused';
  /** 只有前几个计划；不写是四个进行中的加一个归档的 */
  plans?: number;
  settings?: Partial<Settings>;
  /** 换掉某个后端命令的返回值 */
  replies?: Record<string, unknown>;
  /** 点一下写着这些字的按钮 */
  click?: string;
  /** 鼠标停在这个元素上（选择器） */
  hover?: string;
  /** 固定的窗口大小；不写是 1200×780，内容更高的页面加高到放得下 */
  size?: [number, number];
}

type Row = Omit<Scene, 'theme'>;

const ANALOG: Partial<Settings> = { timerStyle: 'analog' };
const COUNT_UP: Partial<Settings> = { timerDisplay: 'countUp' };

const MAIN: Row[] = [
  { name: '今天-电子表-倒计时', url: '/#/today' },
  { name: '今天-电子表-倒计时已超出', url: '/#/today', timer: 'over' },
  { name: '今天-电子表-正计时已超出', url: '/#/today', timer: 'over', settings: COUNT_UP },
  { name: '今天-电子表-没有目标', url: '/#/today', timer: 'noTarget' },
  { name: '今天-物理秒表-倒计时', url: '/#/today', settings: ANALOG },
  { name: '今天-物理秒表-已超出', url: '/#/today', timer: 'over', settings: ANALOG },
  { name: '月历-多个计划', url: '/#/' },
  { name: '月历-一个计划', url: '/#/', plans: 1 },
  { name: '计划-四个', url: '/#/plans' },
  { name: '计划-一个', url: '/#/plans', plans: 1 },
  { name: '计划-没有', url: '/#/plans', plans: 0 },
  { name: '计划-新建面板', url: '/#/plans', click: '新建计划' },
  { name: '设置-通用', url: '/#/settings/general' },
  { name: '设置-外观', url: '/#/settings/appearance' },
  { name: '设置-计时', url: '/#/settings/timer' },
  { name: '设置-悬浮窗', url: '/#/settings/float' },
  { name: '设置-计划', url: '/#/settings/plans' },
  { name: '设置-关于', url: '/#/settings/about' },
];

const FLOAT_FORMS = { 极简: 'minimal', 翻页: 'flip', 小圆表: 'dial' } as const;
const FLOAT: Omit<Row, 'url'>[] = [
  { name: '倒计时' },
  { name: '倒计时已超出', timer: 'over' },
  { name: '正计时已超出', timer: 'over', settings: COUNT_UP },
  { name: '没有目标', timer: 'noTarget' },
  { name: '暂停', timer: 'paused' },
];

const THEMES = { 浅色: 'light', 深色: 'dark' } as const;
const inThemes = (rows: Row[]) =>
  Object.entries(THEMES).flatMap(([label, theme]) =>
    rows.map((row): Scene => ({ ...row, theme, name: `${row.name}-${label}` })),
  );

const floats = Object.entries(FLOAT_FORMS).flatMap(([label, floatForm]) => {
  const float = (row: Omit<Row, 'url'>): Row => ({
    ...row,
    name: `悬浮窗-${label}-${row.name}`,
    url: '/float.html',
    size: [320, 140],
    settings: { floatForm, ...row.settings },
  });
  const hover = float({ name: '悬停', hover: '.w' });
  return [...inThemes(FLOAT.map(float)), { ...hover, theme: 'dark' } satisfies Scene];
});

export const scenes: Scene[] = [
  ...inThemes(MAIN),
  { name: '最小窗口-今天', url: '/#/today', theme: 'light', size: [960, 640] },
  { name: '最小窗口-计划', url: '/#/plans', theme: 'light', size: [960, 640] },
  {
    name: '系统材质',
    url: '/#/today',
    theme: 'light',
    settings: { windowMaterial: 'mica', windowOpacity: 30 },
    replies: { sync_window_material: true },
  },
  ...floats,
];

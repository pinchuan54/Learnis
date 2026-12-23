/** 要截的画面，一行一个；加场景只加一行，加皮肤不用改这里 */
import type { Away, Settings } from '../../src/api/types';
import type { Skin } from '../../src/skin/format';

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
  /** 第 1000 毫秒从 from 按下，400 毫秒里匀速拖过 by 这么远；drop 是拖完松手 */
  drag?: { from: [x: number, y: number]; by: [x: number, y: number]; drop?: boolean };
  /** 悬浮窗：第几毫秒时暂停 */
  pause?: number;
  /** 停在第几毫秒；不写是 1900，走过了一秒、动画都播完 */
  at?: number;
  /** 固定的窗口大小；不写是 1200×780，内容更高的页面加高到放得下 */
  size?: [number, number];
}

type Row = Omit<Scene, 'theme'>;

const ANALOG: Partial<Settings> = { timerStyle: 'analog' };
const MATERIAL: Partial<Settings> = { windowMaterial: 'mica', windowOpacity: 30 };
const COUNT_UP: Partial<Settings> = { timerDisplay: 'countUp' };
/** 离开了 28 分钟，刚回来 */
const AWAY: Away = {
  sessionId: 1,
  planId: 1,
  leftAt: Date.UTC(2026, 11, 22, 7),
  backAt: Date.UTC(2026, 11, 22, 7, 28),
  idle: true,
};

const MAIN: Row[] = [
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
  {
    name: '离开卡片-扣除后保持暂停',
    url: '/#/today',
    timer: 'paused',
    settings: { awayContinue: false },
    replies: { get_away: AWAY },
  },
];

/** 拖着调时间、切换正 / 倒计时的途中。电子计时器拖的是分钟，物理秒表拖的是分针 */
const MINUTE = { from: [391, 431], by: [0, -150] } satisfies Scene['drag'];
const MINUTE_HAND = { from: [347, 485], by: [-25, -60] } satisfies Scene['drag'];
const MAIN_MOVING = [
  { name: '今天-电子计时器-拖动途中', drag: MINUTE, at: 1400 },
  { name: '今天-电子计时器-刚松手', drag: { ...MINUTE, drop: true }, at: 1500 },
  { name: '今天-电子计时器-调完以后', drag: { ...MINUTE, drop: true }, at: 3300 },
  { name: '今天-电子计时器-切换途中', click: '正计时', at: 250 },
  { name: '今天-物理秒表-拖动途中', settings: ANALOG, drag: MINUTE_HAND, at: 1400 },
  {
    name: '今天-物理秒表-刚松手',
    settings: ANALOG,
    drag: { ...MINUTE_HAND, drop: true },
    at: 1500,
  },
  { name: '今天-物理秒表-切换途中', settings: ANALOG, click: '正计时', at: 250 },
].map((row): Scene => ({ ...row, url: '/#/today', theme: 'dark' }));

/** 每个皮肤都看一遍的状态 */
type State = Omit<Row, 'url'>;
const STATES: State[] = [
  { name: '倒计时' },
  { name: '倒计时已超出', timer: 'over' },
  { name: '正计时已超出', timer: 'over', settings: COUNT_UP },
  { name: '没有目标', timer: 'noTarget' },
];
/** 动画走到一半的样子。第 1000 毫秒走过一秒；鼠标第 100 毫秒停上去，再过 120 毫秒展开 */
const HOVER = { hover: '.w, .shape > *' };
const FLOAT_MOVING: State[] = [
  { name: '悬停', ...HOVER },
  { name: '展开途中', ...HOVER, at: 300 },
  { name: '走秒途中', at: 1120 },
  { name: '走秒快完', at: 1350 },
  { name: '暂停途中', pause: 1200, at: 1400 },
];

const THEMES = { 浅色: 'light', 深色: 'dark' } as const;
const inThemes = (rows: Row[]) =>
  Object.entries(THEMES).flatMap(([label, theme]) =>
    rows.map((row): Scene => ({ ...row, theme, name: `${row.name}-${label}` })),
  );

/** 一个皮肤要看的画面：它能用在主窗口还是悬浮窗，就在哪里看 */
function ofSkin([file, { name, main, float, options = {} }]: [string, Skin]): Scene[] {
  const other = Object.entries(options).map(([key, { default: usual, choices }]) => [
    key,
    choices ? choices.find(([value]) => value !== usual)![0] : !usual,
  ]);
  const states = [...STATES];
  if (other.length)
    states.push({ name: '换选项', settings: { skinOptions: Object.fromEntries(other) } });

  const today = (state: State): Row => ({
    ...state,
    name: `今天-${name}-${state.name}`,
    url: '/#/today',
    settings: { timerStyle: file, ...state.settings },
  });
  const floating = (state: State): Row => ({
    ...state,
    name: `悬浮窗-${name}-${state.name}`,
    url: '/float.html',
    size: [320, 140],
    settings: { floatForm: file, ...state.settings },
  });
  return [
    ...inThemes(main ? states.map(today) : []),
    ...inThemes(float ? [...states, { name: '暂停', timer: 'paused' } as const].map(floating) : []),
    ...(float ? FLOAT_MOVING : []).map((row): Scene => ({ ...floating(row), theme: 'dark' })),
  ];
}

/** skins 是 skins/ 里的每一个：文件名和内容 */
export const scenesOf = (skins: [string, Skin][]): Scene[] => [
  ...inThemes(MAIN),
  ...MAIN_MOVING,
  { name: '最小窗口-今天', url: '/#/today', theme: 'light', size: [960, 640] },
  { name: '最小窗口-计划', url: '/#/plans', theme: 'light', size: [960, 640] },
  ...[
    { name: '系统材质', settings: MATERIAL },
    { name: '系统材质-物理秒表', settings: { ...MATERIAL, ...ANALOG } },
  ].map((row): Scene => {
    return { ...row, url: '/#/today', theme: 'light', replies: { sync_window_material: true } };
  }),
  ...skins.flatMap(ofSkin),
];

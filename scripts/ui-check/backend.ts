/** 假后端：按场景回答产品的全部查询。数据都标了接口类型，后端类型变了，类型检查会提醒更新这里 */
import { emit } from '@tauri-apps/api/event';
import type * as Api from '../../src/api/types';
import { readout } from '../../src/lib/readout';
import { EPOCH } from './clock';
import type { Scene } from './scenes';

const TODAY = '2026-12-22';
const MINUTE = 60_000;
const DAY = 1440 * MINUTE;
const dateKey = (ms: number) => new Date(ms).toISOString().slice(0, 10);
const sum = <T>(list: T[], pick: (item: T) => number) => list.reduce((n, x) => n + pick(x), 0);

const SETTINGS: Api.Settings = {
  timezone: 'system',
  shortfallDefault: 'suspend',
  countdownReminder: true,
  timerStyle: 'digital',
  timerDisplay: 'countDown',
  toggleHotkey: 'Ctrl+Shift+F12',
  closeToTray: true,
  silentStart: false,
  floatOnStart: false,
  longSessionMinutes: 180,
  awayPause: true,
  awayMinutes: 10,
  showCalendarLegend: true,
  showAppName: true,
  floatAuto: true,
  floatHotkey: 'Ctrl+Shift+F11',
  floatForm: 'minimal',
  floatFlow: 'ruler',
  floatProgress: true,
  floatFlipProgress: false,
  floatSkin: 'dark',
  floatScale: 100,
  floatPinButton: false,
  floatGrip: false,
  floatDim: false,
  floatLocked: false,
  windowMaterial: 'mica',
  windowOpacity: 0,
};

/** daily：每个学习日的目标（分钟）；done：完成了几成 */
type Plan = Api.PlanSummary & { daily: number };
type PlanRow = Pick<Plan, 'id' | 'name' | 'color' | 'goal' | 'daily'> & { done: number };
const plan = ({ done, ...row }: PlanRow, more: Partial<Plan> = {}): Plan => ({
  startDate: '2026-10-01',
  endDate: '2027-06-30',
  studyWeekdays: 0b1111111,
  studyDayCount: 273,
  archived: false,
  createdAt: 0,
  updatedAt: 0,
  recentSeconds: [],
  totalMinutes: row.daily * 273,
  studiedSeconds: row.daily * 273 * 60 * done,
  ...row,
  ...more,
});
const WEEKEND = { studyWeekdays: 0b1100000, studyDayCount: 78 };
/** 编号从 1 开始连着排 */
const PLANS = [
  plan({
    id: 1,
    name: 'After Effects',
    color: 'blue',
    goal: '能做片头动画',
    daily: 150,
    done: 0.27,
  }),
  plan({ id: 2, name: '英语听力', color: 'orange', goal: '听懂公开课', daily: 60, done: 0.34 }),
  plan({ id: 3, name: '数据结构与算法', color: 'green', goal: '', daily: 45, done: 0.22 }),
  plan({ id: 4, name: '素描', color: 'purple', goal: '画静物', daily: 90, done: 0.48 }, WEEKEND),
  plan({ id: 5, name: '摄影后期', color: 'gray', goal: '', daily: 0, done: 0 }, { archived: true }),
];
/** 第一个计划今天的目标（分钟）；它今天已经学了 1 小时 52 分 */
const TARGETS = { running: 150, paused: 150, over: 90, noTarget: 0 };
/** 过去各天学了目标的几成，循环取，有多有少 */
const RATIOS = [1, 0.6, 1.4, 0, 1, 0.35, 1.1];

export function createBackend(scene: Scene): Record<string, (args: never) => unknown> {
  const { timer = 'running', pause = Infinity } = scene;
  const settings: Api.Settings = { ...SETTINGS, floatSkin: scene.theme, ...scene.settings };
  const plans = PLANS.slice(0, scene.plans);
  /** 只留场景里有的计划的数据 */
  const known = (item: { planId: number | null }) => (item.planId ?? 0) <= plans.length;

  // ---------- 今天 ----------
  const ago = (minutes: number) => EPOCH - minutes * MINUTE;
  const auto = { source: 'timer', note: '' } as const;
  const manual = { source: 'manual', note: '精听第 12 课' } as const;
  const endAt = timer === 'paused' ? EPOCH : null;
  const current: Api.Session = { id: 3, planId: 1, startAt: ago(65.6), endAt, ...auto };
  const sessions: Api.Session[] = [
    { id: 1, planId: 1, startAt: ago(385), endAt: ago(340), ...auto },
    { id: 2, planId: 2, startAt: ago(310), endAt: ago(265), ...manual },
    current,
  ];
  const corrections: Api.Correction[] = [{ planId: 1, date: TODAY, seconds: 97 }];
  const todos: Api.Todo[] = [
    { id: 1, date: TODAY, planId: 1, title: '跟做关键帧缓动练习', done: true, sortOrder: 1 },
    { id: 2, date: TODAY, planId: 2, title: '整理第 12 课生词', done: false, sortOrder: 2 },
    { id: 3, date: TODAY, planId: null, title: '买一块手写板', done: false, sortOrder: 3 },
  ];
  const moved = [{ date: TODAY, minutes: 30 }];
  const adjustments: Api.Adjustment[] = [
    {
      id: 1,
      planId: 2,
      fromDate: '2026-12-20',
      mode: 'split',
      auto: true,
      items: moved,
      createdAt: 0,
    },
  ];
  const pending: Api.PendingShortfall[] = [
    { planId: 1, planName: PLANS[0].name, date: '2026-12-20', minutes: 60 },
    { planId: 2, planName: PLANS[1].name, date: '2026-12-18', minutes: 24 },
  ];

  /** 某个计划某天的目标和已学 */
  const entryOn = ({ id, name, color, ...data }: Plan, date: string): Api.DayPlanEntry => {
    const isToday = date === TODAY;
    const isStudyDay = ((data.studyWeekdays >> ((new Date(date).getUTCDay() + 6) % 7)) & 1) > 0;
    const daily = isToday && id === 1 ? TARGETS[timer] : data.daily;
    const baseMinutes = isStudyDay ? daily : 0;
    const incomingMinutes = isToday && id === 2 ? 30 : 0;
    const targetMinutes = baseMinutes + incomingMinutes;
    const ratio = date < TODAY ? RATIOS[(Number(date.slice(8)) * 3 + id) % 7] : 0;
    const mine = sessions.filter((session) => session.planId === id);
    const studiedSeconds = isToday
      ? sum(mine, (session) => ((session.endAt ?? EPOCH) - session.startAt) / 1000) +
        (id === 1 ? corrections[0].seconds : 0)
      : targetMinutes * 60 * ratio;
    const minutes = { baseMinutes, incomingMinutes, outgoingMinutes: 0, targetMinutes };
    return { planId: id, name, color, isStudyDay, ...minutes, studiedSeconds, pendingMinutes: 0 };
  };

  // ---------- 月历 ----------
  const dayCell = (date: string, index: number): Api.DayCell => {
    const entries = plans.map((item) => entryOn(item, date));
    const targetMinutes = sum(entries, (entry) => entry.targetMinutes);
    const studiedSeconds = sum(entries, (entry) => entry.studiedSeconds);
    const left = targetMinutes - studiedSeconds / 60;
    const missed = date < TODAY && left > 0 && index % 2 > 0;
    const status = () => {
      if (targetMinutes === 0) return 'rest';
      if (left < -5) return 'overtime';
      if (missed) return 'missed';
      if (left <= 0 || date < TODAY) return 'done';
      return date === TODAY ? 'progress' : 'future';
    };
    return {
      date,
      targetMinutes,
      studiedSeconds,
      planCount: entries.length,
      adjusted: index % 9 === 3,
      pendingMinutes: missed ? Math.ceil(left) : 0,
      status: status(),
      plans: entries,
    };
  };
  const monthOf = (year: number, month: number): Api.MonthOverview => {
    const first = Date.UTC(year, month - 1, 1);
    const length = (Date.UTC(year, month, 1) - first) / DAY;
    const days = Array.from({ length }, (_, i) => dayCell(dateKey(first + i * DAY), i));
    const totals = plans.map(({ id }, i) => ({
      planId: id,
      targetMinutes: sum(days, (day) => day.plans[i].targetMinutes),
      studiedSeconds: sum(days, (day) => day.plans[i].studiedSeconds),
    }));
    const listed = totals.filter((total) => total.targetMinutes + total.studiedSeconds > 0);
    return { year, month, today: TODAY, days, plans: listed };
  };

  // ---------- 悬浮窗 ----------
  /** 推给悬浮窗的内容。规则在 Rust 的 float/reading.rs，这里照着算出场景用得到的部分（最多超出一轮） */
  const floatView = (): Api.FloatView => {
    const { floatForm: skin, timerDisplay } = settings;
    const gone = Math.min(Date.now() - EPOCH, pause);
    const running = timer !== 'paused' && gone < pause;
    const today = entryOn(plans[0], TODAY);
    const studied = today.studiedSeconds + (timer === 'paused' ? 0 : gone / 1000);
    const target = today.targetMinutes * 60;
    const learned = Math.floor(studied);
    const { display, sign, seconds, dir, over } = readout(timerDisplay, target, learned);
    const [h, m, ss] = [seconds / 3600, (seconds % 3600) / 60, seconds % 60].map(Math.floor);
    const pad = (n: number) => String(n).padStart(2, '0');
    const [mm, down] = [pad(m), display === 'countDown'];
    const passed = target > 0 ? learned / target - Number(over) : 1;
    const dark = scene.theme === 'dark';
    const [plan, overtime] = dark ? ['#0a84ff', '#ff9f0a'] : ['#007aff', '#ff9500'];
    const level = over || target === 0 ? 1 : 0;
    return {
      reading: {
        texts: {
          clock: `${sign}${h > 0 ? `${h}:${mm}` : m}:${pad(ss)}`,
          hm: `${sign}${h}:${mm}`,
          h: h > 0 ? String(h) : '',
          mm,
          ss: pad(ss),
          sign,
        },
        studied,
        seconds: seconds + dir * (studied - learned),
        dir: dir < 0 ? -1 : 1,
        progress: Math.round(passed * 400) / 400,
        state: { running, over, drain: down && !over, under: over && !down, level },
        colors: { plan, accent: level ? overtime : plan, under: plan },
      },
      skin,
      options: {
        flow: settings.floatFlow,
        today: skin === 'flip' ? settings.floatFlipProgress : settings.floatProgress,
        pin: settings.floatPinButton && skin !== 'dial',
      },
      dark,
      ax: 'end',
      ay: 'start',
      held: null,
      scale: settings.floatScale,
      grip: settings.floatGrip,
      dim: settings.floatDim,
      locked: settings.floatLocked,
    };
  };
  // at 是以前的页面对表用的
  const pushFloat = () => void emit('float-view', { ...floatView(), at: Date.now() });

  const recent = Array.from({ length: 14 }, (_, i) => dateKey(EPOCH - (13 - i) * DAY));
  const summaries: Api.PlanSummary[] = plans.map((item) => ({
    ...item,
    recentSeconds: recent.map((date) => entryOn(item, date).studiedSeconds),
  }));
  const screen = { position: { x: 0, y: 0 }, size: { width: 3840, height: 2160 } };
  const monitor = { name: '', scaleFactor: window.devicePixelRatio, ...screen, workArea: screen };
  const nothing = () => null;

  return {
    get_clock: (): Api.Clock => ({ nowMs: Date.now(), today: TODAY, timezone: 'Asia/Shanghai' }),
    get_settings: () => settings,
    get_autostart: () => true,
    list_timezones: () => ['Asia/Shanghai', 'Asia/Tokyo', 'Europe/London'],
    list_plans: ({ includeArchived }: { includeArchived: boolean }) =>
      summaries.filter((item) => includeArchived || !item.archived),
    preview_plan: (): Api.AllocationPreview => ({
      studyDayCount: 30,
      minDailyMinutes: 200,
      maxDailyMinutes: 200,
    }),
    get_month: ({ year, month }: { year: number; month: number }) => monthOf(year, month),
    get_day: ({ date }: { date: string }): Api.DayDetail => ({
      date,
      today: TODAY,
      plans: plans.filter((item) => !item.archived).map((item) => entryOn(item, date)),
      sessions: sessions.filter(known),
      corrections: corrections.filter(known),
      todos: todos.filter(known),
      adjustments: adjustments.filter(known),
    }),
    get_timer_status: (): Api.TimerStatus => ({
      nowMs: EPOCH,
      today: TODAY,
      running: plans.length && timer !== 'paused' ? current : null,
      planToday: plans.length ? entryOn(plans[0], TODAY) : null,
    }),
    get_countdown_reminder: nothing,
    get_away: nothing,
    list_pending: () => pending.filter(known),
    float_is_open: () => false,
    float_ready: () => {
      pushFloat();
      if (timer !== 'paused') setInterval(pushFloat, 1000);
      if (pause < Infinity) setTimeout(pushFloat, pause);
    },
    fit_float: () => void emit('float-shown'),
    set_float_passthrough: nothing,
    main_window_ready: nothing,
    sync_window_material: () => false,
    'plugin:window|theme': () => scene.theme,
    'plugin:window|set_theme': nothing,
    'plugin:window|is_visible': () => true,
    'plugin:window|is_minimized': () => false,
    'plugin:window|is_maximized': () => false,
    'plugin:window|primary_monitor': () => monitor,
    'plugin:window|set_size': nothing,
    'plugin:window|set_position': nothing,
    'plugin:window|show': nothing,
    ...Object.fromEntries(Object.entries(scene.replies ?? {}).map(([k, v]) => [k, () => v])),
  };
}

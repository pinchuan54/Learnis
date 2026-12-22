/**
 * 与 Rust 端 `src-tauri/src/domain/model.rs`、`settings.rs` 对应的数据类型。
 * 约定：日期为 `YYYY-MM-DD` 字符串，时间点为 UTC 毫秒，计划时长以分钟计，学习时长以秒计。
 */

/** 计划颜色名，前端映射到具体色值 */
export type PlanColor =
  'blue' | 'purple' | 'pink' | 'red' | 'orange' | 'yellow' | 'green' | 'teal' | 'gray';

export interface Plan {
  id: number;
  name: string;
  /** 想达到的水平 / 目标说明 */
  goal: string;
  color: PlanColor;
  totalMinutes: number;
  startDate: string;
  endDate: string;
  /** 学习日位掩码：bit0 = 周一 … bit6 = 周日 */
  studyWeekdays: number;
  archived: boolean;
  createdAt: number;
  updatedAt: number;
}

export interface PlanInput {
  name: string;
  goal: string;
  color: PlanColor;
  totalMinutes: number;
  startDate: string;
  endDate: string;
  studyWeekdays: number;
}

export interface PlanSummary extends Plan {
  /** 累计学习时长（含超额和正在进行的计时） */
  studiedSeconds: number;
  studyDayCount: number;
  /** 最近 14 天（到今天为止，从早到晚）每天的学习秒数 */
  recentSeconds: number[];
}

export interface AllocationPreview {
  studyDayCount: number;
  minDailyMinutes: number;
  maxDailyMinutes: number;
}

export type SessionSource = 'timer' | 'manual';

export interface Session {
  id: number;
  planId: number;
  startAt: number;
  /** 为空表示正在计时 */
  endAt: number | null;
  source: SessionSource;
  note: string;
}

export interface SessionInput {
  planId: number;
  startAt: number;
  endAt: number;
  note?: string;
}

export interface PlanDayProgress {
  planId: number;
  targetMinutes: number;
  studiedSeconds: number;
}

export interface TimerStatus {
  nowMs: number;
  today: string;
  running: Session | null;
  /** 正在计时的计划今天的目标与已学 */
  planToday: PlanDayProgress | null;
}

/** 未达标时长的处理方式：均分到后续学习日 / 拆分到指定日子 / 全加到下一个学习日 */
export type AdjustMode = 'spread' | 'split' | 'nextDay';

export interface AdjustItem {
  date: string;
  minutes: number;
}

export interface AdjustRequest {
  planId: number;
  fromDate: string;
  minutes: number;
  mode: AdjustMode;
  /** 仅 split 使用 */
  items?: AdjustItem[];
}

export interface Adjustment {
  id: number;
  planId: number;
  fromDate: string;
  mode: AdjustMode;
  /** 是否由默认处理方式自动生成 */
  auto: boolean;
  items: AdjustItem[];
  createdAt: number;
}

export interface PendingShortfall {
  planId: number;
  planName: string;
  date: string;
  minutes: number;
}

export interface Todo {
  id: number;
  date: string;
  planId: number | null;
  title: string;
  done: boolean;
  sortOrder: number;
}

export interface TodoInput {
  date: string;
  planId?: number | null;
  title: string;
}

export interface TodoPatch {
  title?: string;
  done?: boolean;
  /** 传 null 取消关联计划 */
  planId?: number | null;
}

export interface DayPlanEntry {
  planId: number;
  name: string;
  color: PlanColor;
  isStudyDay: boolean;
  /** 实际目标 = 基础分配 - 调出 + 调入 */
  targetMinutes: number;
  baseMinutes: number;
  incomingMinutes: number;
  outgoingMinutes: number;
  studiedSeconds: number;
  /** 过去的日子里尚未处理的未达标分钟数 */
  pendingMinutes: number;
}

/**
 * 月历中一天的状态（由后端计算）：休息 / 未开始 / 进行中 / 达标 / 多学 / 没学够。
 * 多学按月历显示的小时数判定：已学显示得比目标大，或没有目标却学了。
 */
export type DayStatus = 'rest' | 'future' | 'progress' | 'done' | 'overtime' | 'missed';

export interface DayCell {
  date: string;
  targetMinutes: number;
  studiedSeconds: number;
  planCount: number;
  adjusted: boolean;
  pendingMinutes: number;
  status: DayStatus;
  /** 当天各计划的目标与已学（顺序同计划列表） */
  plans: PlanDayProgress[];
}

export interface MonthOverview {
  year: number;
  month: number;
  today: string;
  days: DayCell[];
  /** 各计划本月合计的目标与已学，本月没有目标也没学过的计划不列 */
  plans: PlanDayProgress[];
}

/** 手动修正：在计时器上拖动调整的学习时长，每个计划每天一笔净值 */
export interface Correction {
  planId: number;
  date: string;
  /** 秒，正数是多学、负数是少学 */
  seconds: number;
}

export interface DayDetail {
  date: string;
  today: string;
  plans: DayPlanEntry[];
  sessions: Session[];
  corrections: Correction[];
  todos: Todo[];
  adjustments: Adjustment[];
}

export interface Clock {
  nowMs: number;
  today: string;
  /** 实际使用的 IANA 时区名 */
  timezone: string;
}

export type ShortfallDefault = 'suspend' | 'spread' | 'nextDay';
export type TimerStyle = 'digital' | 'analog';
export type TimerDisplay = 'countDown' | 'countUp';

export interface Settings {
  /** `system` 或 IANA 时区名 */
  timezone: string;
  shortfallDefault: ShortfallDefault;
  /** 倒计时归零（今天的目标学完）时提醒，由用户选择继续或暂停；计时从不自动停下 */
  countdownReminder: boolean;
  timerStyle: TimerStyle;
  timerDisplay: TimerDisplay;
  toggleHotkey: string;
  closeToTray: boolean;
  /** 静默启动：开机自启时不显示窗口，只在托盘运行 */
  silentStart: boolean;
  /** 每次启动时打开悬浮窗（和静默启动各自独立） */
  floatOnStart: boolean;
  /** 单次计时超过多少分钟提醒，0 表示不提醒 */
  longSessionMinutes: number;
  /** 离开电脑时自动暂停计时，回来后选择保留或扣除离开的时间 */
  awayPause: boolean;
  /** 键鼠多少分钟没动算离开（3 ~ 60） */
  awayMinutes: number;
  /** 月历下方显示图例（各颜色的含义） */
  showCalendarLegend: boolean;
  /** 顶部导航左上角显示应用名称（关闭后只显示标志） */
  showAppName: boolean;
  /** 计时中把主窗口关到托盘或最小化时，自动出现悬浮窗 */
  floatAuto: boolean;
  /** 显示 / 隐藏悬浮窗的全局快捷键 */
  floatHotkey: string;
  floatForm: FloatForm;
  floatFlow: FloatFlow;
  /** 极简、小圆表显示今天的进度 */
  floatProgress: boolean;
  /** 翻页底部的进度细线（单独设置，默认不显示） */
  floatFlipProgress: boolean;
  floatSkin: FloatSkin;
  /** 悬浮窗大小，百分比（80 ~ 200） */
  floatScale: number;
  /** 开始 / 暂停按钮一直显示（极简、翻页） */
  floatPinButton: boolean;
  /** 悬停时显示拖角（在贴边方向的对角） */
  floatGrip: boolean;
  /** 鼠标离开一会儿后变成半透明 */
  floatDim: boolean;
  /** 锁定位置，拖不动 */
  floatLocked: boolean;
  windowMaterial: WindowMaterial;
  /** 窗口不透明度，百分比：0 是系统材质本来的样子，100 完全不透明 */
  windowOpacity: number;
}

/** 主窗口的系统材质：Mica 取桌面壁纸的颜色，Acrylic 模糊窗口后面的内容 */
export type WindowMaterial = 'mica' | 'acrylic' | 'none';

/** 悬浮窗形态：极简 / 翻页 / 小圆表 */
export type FloatForm = 'minimal' | 'flip' | 'dial';

/** 悬浮窗的时间流逝感：刻度带 / 分钟线 / 秒脉搏 / 不显示 */
export type FloatFlow = 'ruler' | 'minuteLine' | 'pulse' | 'none';

/** 悬浮窗配色：白 / 黑 / 跟随系统（和 Learnis 的外观分开设置） */
export type FloatSkin = 'light' | 'dark' | 'system';

/** 这一刻的读数，规则都在后端算好（Rust 端 float::reading::Reading） */
export interface Reading {
  /** 整段时间、时:分、时、分、秒、前面的「+」；空的不显示 */
  texts: Record<'clock' | 'hm' | 'h' | 'mm' | 'ss' | 'sign', string>;
  /** 今天已学多少秒（带小数），一直在变大 */
  studied: number;
  /** 表上的秒数（带小数），和它在变大（1）还是变小（-1） */
  seconds: number;
  dir: 1 | -1;
  /** 今天的进度，0 ~ 1，一格一格走 */
  progress: number;
  state: {
    running: boolean;
    /** 学过今天的目标了 */
    over: boolean;
    /** 进度亮的是还剩的那一段（倒计时） */
    drain: boolean;
    /** 进度下面垫着整条的上一轮 */
    under: boolean;
    /** 没学满是 0，学过目标后是第几轮（1 ~ 3） */
    level: number;
  };
  /** 计划色、当前强调色（学过目标后一轮比一轮深）、垫在下面的上一轮的颜色 */
  colors: Record<'plan' | 'accent' | 'under', string>;
}

/** 主窗口停在哪：关到托盘时交给后端，再打开时还回来 */
export interface LeftPage {
  /** 哪一页，如 `#/today` */
  hash: string;
  kept: Record<string, unknown>;
}

export type FloatEdge = 'start' | 'end';

/** 悬浮窗上能按的部件 */
export type FloatPart = 'toggle' | 'grip' | 'body';

/** 量出来的悬浮窗大小：收起时的宽高、展开时多出的宽度（逻辑像素），和量的时候是多大（百分比） */
export interface FloatShape {
  width: number;
  height: number;
  growth: number;
  scale: number;
}

/** 后端推给悬浮窗页面的一份内容（Rust 端 float::content::View） */
export interface FloatView {
  reading: Reading;
  skin: FloatForm;
  options: {
    flow: FloatFlow;
    /** 显示今天的进度 */
    today: boolean;
    /** 开始 / 暂停按钮一直显示 */
    pin: boolean;
  };
  dark: boolean;
  /** 横竖各贴着屏幕哪一头（左、上是 start），没贴边是 null；窗口里靠那边对齐 */
  ax: FloatEdge | null;
  ay: FloatEdge | null;
  /** 正在拖动、拖角缩放 */
  held: 'move' | 'resize' | null;
  /** 大小，百分比 */
  scale: number;
  grip: boolean;
  /** 不用时变淡 */
  dim: boolean;
  locked: boolean;
  /** 读数是哪一刻的，UTC 毫秒 */
  at: number;
}

/** 等待用户处理的倒计时归零提醒 */
export interface CountdownReminder {
  /** 提醒针对的那次计时 */
  sessionId: number;
  planName: string;
  targetMinutes: number;
}

/** 一次离开：计时停在离开处，等用户回来选择保留或扣除 */
export interface Away {
  /** 停在离开处的那次计时 */
  sessionId: number;
  planId: number;
  /** 离开的时刻（计时停在这里），UTC 毫秒 */
  leftAt: number;
  /** 回来的时刻 */
  backAt: number;
  /** 键鼠没动判定的离开；睡眠、关机、退出程序为 false */
  idle: boolean;
}

/** 可以更新到的新版本 */
export interface UpdateInfo {
  /** 新版本号，如 `0.1.3` */
  version: string;
  currentVersion: string;
  /** 更新说明（纯文本，可能有多行） */
  notes: string | null;
}

/** 下载更新的进度，单位字节 */
export interface UpdateProgress {
  downloaded: number;
  /** 服务器没给出文件大小时为 null */
  total: number | null;
}

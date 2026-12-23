import { invoke } from '@tauri-apps/api/core';
import type {
  AdjustRequest,
  Adjustment,
  AllocationPreview,
  Away,
  Clock,
  CountdownReminder,
  DayDetail,
  FloatPart,
  LeftPage,
  MonthOverview,
  PendingShortfall,
  Plan,
  PlanInput,
  PlanSummary,
  Session,
  SessionInput,
  Settings,
  TimerStatus,
  Todo,
  TodoInput,
  TodoPatch,
  UpdateInfo,
} from './types';

export type ApiErrorCode = 'database' | 'invalid' | 'not_found' | 'conflict' | 'internal';

/** Rust 端返回的错误；message 已是可直接展示给用户的中文 */
export class ApiError extends Error {
  readonly code: ApiErrorCode;

  constructor(code: ApiErrorCode, message: string) {
    super(message);
    this.name = 'ApiError';
    this.code = code;
  }
}

const ERROR_CODES: readonly ApiErrorCode[] = [
  'database',
  'invalid',
  'not_found',
  'conflict',
  'internal',
];

/** 把 invoke 抛出的任意错误统一转换成 ApiError */
export function toApiError(error: unknown): ApiError {
  if (error instanceof ApiError) {
    return error;
  }
  if (typeof error === 'object' && error !== null && 'message' in error) {
    const { code, message } = error as { code?: unknown; message?: unknown };
    const knownCode = ERROR_CODES.find((item) => item === code) ?? 'internal';
    return new ApiError(knownCode, String(message));
  }
  return new ApiError('internal', typeof error === 'string' ? error : '发生未知错误');
}

let waiting = 0;
/** 有请求还没回来（保存、下载更新、拖动后的一串请求） */
export const isWaiting = () => waiting > 0;

async function call<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  waiting += 1;
  try {
    return await invoke<T>(command, args);
  } catch (error) {
    throw toApiError(error);
  } finally {
    waiting -= 1;
  }
}

/** 所有后端命令；参数名与 Rust 命令一致（camelCase） */
export const api = {
  // 时间与设置
  getClock: () => call<Clock>('get_clock'),
  getSettings: () => call<Settings>('get_settings'),
  updateSettings: (patch: Partial<Settings>) => call<Settings>('update_settings', { patch }),
  /** 系统里是否已登记开机自启 */
  getAutostart: () => call<boolean>('get_autostart'),
  /** 打开或关闭开机自启，返回系统里的实际状态 */
  setAutostart: (enabled: boolean) => call<boolean>('set_autostart', { enabled }),
  listTimezones: () => call<string[]>('list_timezones'),

  // 计划
  listPlans: (includeArchived = false) => call<PlanSummary[]>('list_plans', { includeArchived }),
  previewPlan: (input: PlanInput) => call<AllocationPreview>('preview_plan', { input }),
  createPlan: (input: PlanInput) => call<Plan>('create_plan', { input }),
  updatePlan: (id: number, input: PlanInput) => call<Plan>('update_plan', { id, input }),
  setPlanArchived: (id: number, archived: boolean) =>
    call<Plan>('set_plan_archived', { id, archived }),
  deletePlan: (id: number) => call<void>('delete_plan', { id }),

  // 概览
  getMonth: (year: number, month: number) => call<MonthOverview>('get_month', { year, month }),
  getDay: (date: string) => call<DayDetail>('get_day', { date }),

  // 计时与学习记录
  getTimerStatus: () => call<TimerStatus>('get_timer_status'),
  startTimer: (planId: number) => call<TimerStatus>('start_timer', { planId }),
  stopTimer: () => call<TimerStatus>('stop_timer'),
  /** 拖动计时器后记一笔手动修正；heldMs 是计时中按住了多久，不算学习，撤销时是负数 */
  addCorrection: (planId: number, seconds: number, heldMs: number) =>
    call<TimerStatus>('add_correction', { planId, seconds, heldMs }),
  clearCorrection: (planId: number, date: string) =>
    call<void>('clear_correction', { planId, date }),
  addSession: (input: SessionInput) => call<Session>('add_session', { input }),
  updateSession: (id: number, input: SessionInput) =>
    call<Session>('update_session', { id, input }),
  deleteSession: (id: number) => call<void>('delete_session', { id }),
  /** 等待处理的倒计时归零提醒 */
  getCountdownReminder: () => call<CountdownReminder | null>('get_countdown_reminder'),
  /** 处理归零提醒：pause 为真时暂停提醒针对的那次计时，否则继续学习 */
  answerCountdownReminder: (sessionId: number, pause: boolean) =>
    call<void>('answer_countdown_reminder', { sessionId, pause }),
  /** 等待处理的离开（已经回来的） */
  getAway: () => call<Away | null>('get_away'),
  /** 处理离开卡片（用离开的时刻认出是哪一次）：keep 为真时保留离开的时间、接着原来的计时，否则不算这段、从现在开始计时 */
  answerAway: (leftAt: number, keep: boolean) => call<void>('answer_away', { leftAt, keep }),

  // 未达标与调整
  listPending: () => call<PendingShortfall[]>('list_pending'),
  adjustDay: (request: AdjustRequest) => call<Adjustment>('adjust_day', { request }),
  undoAdjustment: (id: number) => call<void>('undo_adjustment', { id }),

  // 待办
  createTodo: (input: TodoInput) => call<Todo>('create_todo', { input }),
  updateTodo: (id: number, patch: TodoPatch) => call<Todo>('update_todo', { id, patch }),
  deleteTodo: (id: number) => call<void>('delete_todo', { id }),
  reorderTodos: (date: string, ids: number[]) => call<Todo[]>('reorder_todos', { date, ids }),

  // 悬浮窗
  /** 进入悬浮窗：打开悬浮窗、收起主窗口 */
  enterFloat: () => call<void>('enter_float'),
  /** 悬浮窗开着没有 */
  floatIsOpen: () => call<boolean>('float_is_open'),
  /** 悬浮窗页面加载好了，后端开始推内容 */
  floatReady: () => call<void>('float_ready'),
  /** 悬浮窗展开时多大（大小 100% 时的逻辑像素），后端据此摆窗口 */
  fitFloat: (size: { width: number; height: number }) => call<void>('fit_float', { size }),
  /** 在悬浮窗上按下左键（at 是按在窗口里的哪一点，物理像素）、按着移动、松手：后两样鼠标在哪由后端自己读 */
  pressFloat: (part: FloatPart, at: { x: number; y: number }) =>
    call<void>('press_float', { part, at }),
  dragFloat: () => call<void>('drag_float'),
  releaseFloat: (part: FloatPart) => call<void>('release_float', { part }),
  /** v0.3.8 以前存在网页里的悬浮窗位置，交给后端保管 */
  importFloatPlacement: (placement: unknown) => call<void>('import_float_placement', { placement }),
  /** 不用鼠标点了悬浮窗上的开始 / 暂停（读屏软件等） */
  toggleFloatTimer: () => call<void>('toggle_float_timer'),
  /** 弹出悬浮窗的右键菜单 */
  showFloatMenu: () => call<void>('show_float_menu'),
  /** 悬浮窗加大、减小多少（百分比） */
  zoomFloat: (by: number) => call<void>('zoom_float', { by }),
  /** 悬浮窗点击穿透：鼠标在形状外面时打开 */
  setFloatPassthrough: (on: boolean) => call<void>('set_float_passthrough', { on }),
  /** 回到主窗口（悬浮窗照旧开着） */
  openMainWindow: () => call<void>('open_main_window'),
  /** 主窗口页面第一次画好了，可以显示出来 */
  mainWindowReady: () => call<void>('main_window_ready'),
  /** 主窗口收起后回答能不能销毁：忙着给 null，不忙就交出停在哪 */
  leaveMainWindow: (page: LeftPage | null) => call<void>('leave_main_window', { page }),
  /** 按设置给主窗口开系统材质，返回是否开成了 */
  syncWindowMaterial: () => call<boolean>('sync_window_material'),

  // 关于与更新
  openProjectPage: () => call<void>('open_project_page'),
  checkUpdate: () => call<UpdateInfo | null>('check_update'),
  /** 下载并安装新版本，成功后应用会自动重启，通常不会返回 */
  installUpdate: () => call<void>('install_update'),
};

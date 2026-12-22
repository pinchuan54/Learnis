import { type CSSProperties, useState } from 'react';
import { useNavigate } from 'react-router';
import { useClock, useMonth, usePlans, useSettings } from '../api/hooks';
import type { MonthOverview, PlanSummary } from '../api/types';
import { ChevronLeftIcon, ChevronRightIcon, PlusIcon } from '../components/icons';
import { Button } from '../components/ui/Button';
import { ProgressRing } from '../components/ui/ProgressRing';
import { PendingPanel } from '../features/adjust/PendingPanel';
import { MonthGrid } from '../features/calendar/MonthGrid';
import { PlanSheet } from '../features/plans/PlanSheet';
import {
  diffDays,
  formatMonthTitle,
  formatShortDate,
  parseDateKey,
  shiftMonth,
} from '../lib/dates';
import {
  formatHourMinute,
  formatHours,
  formatMinutes,
  formatPercent,
  formatSeconds,
} from '../lib/format';
import { useKept } from '../lib/kept';
import { planColorVar } from '../lib/planColors';
import blocks from '../styles/blocks.module.css';
import page from '../styles/page.module.css';
import styles from './CalendarPage.module.css';

/** 月历：主界面 */
export function CalendarPage() {
  const navigate = useNavigate();
  const { data: clock } = useClock();
  const { data: plans } = usePlans();
  const { data: allPlans } = usePlans(true);
  const { data: settings } = useSettings();
  const [view, setView] = useKept<{ year: number; month: number } | null>('calendar.month', null);
  const [creating, setCreating] = useState(false);

  const today = clock ? parseDateKey(clock.today) : null;
  const current = view ?? (today ? { year: today.year, month: today.month } : null);
  const { data: overview } = useMonth(current?.year ?? 0, current?.month ?? 0, current !== null);

  const totals = overview?.days.reduce(
    (sum, cell) => ({
      target: sum.target + cell.targetMinutes,
      studied: sum.studied + cell.studiedSeconds,
    }),
    { target: 0, studied: 0 },
  );
  const noPlans = plans !== undefined && plans.length === 0;
  const isCurrentMonth =
    today && current && today.year === current.year && today.month === current.month;

  return (
    <div className={page.page}>
      <header className={`${page.header} ${page.headerWithActions}`}>
        <div className={page.headerText}>
          <p className={page.eyebrow}>月历</p>
          <h1 className={page.title}>
            {current ? formatMonthTitle(current.year, current.month) : ' '}
          </h1>
          {totals && totals.target + totals.studied > 0 && (
            <p className={page.subtitle}>
              本月已学 {formatHours(totals.studied / 60)} 小时，目标 {formatHours(totals.target)}{' '}
              小时
            </p>
          )}
        </div>
        {current && (
          <div className={page.headerActions}>
            {!isCurrentMonth && (
              <Button className={page.back} onClick={() => setView(null)}>
                回到本月
              </Button>
            )}
            <Button
              iconOnly
              aria-label="上个月"
              onClick={() => setView(shiftMonth(current.year, current.month, -1))}
            >
              <ChevronLeftIcon />
            </Button>
            <Button
              iconOnly
              aria-label="下个月"
              onClick={() => setView(shiftMonth(current.year, current.month, 1))}
            >
              <ChevronRightIcon />
            </Button>
          </div>
        )}
      </header>

      {noPlans ? (
        <section className={styles.hero} aria-labelledby="calendar-empty-title">
          <ProgressRing progress={0.68} size={112} stroke={13} className={styles.ring} />
          <h2 id="calendar-empty-title" className={styles.heroTitle}>
            还没有学习计划
          </h2>
          <p className={styles.heroText}>
            设定一个总时长和期限，Learnis 会把它分配到每一天，
            <br />
            你只需要按下计时器。
          </p>
          <Button
            variant="primary"
            size="lg"
            className={styles.heroButton}
            onClick={() => setCreating(true)}
          >
            <PlusIcon />
            新建计划
          </Button>
        </section>
      ) : (
        <>
          <PendingPanel compact />
          {overview && allPlans && (
            <section className={styles.layout}>
              <div className={styles.card}>
                <MonthGrid
                  overview={overview}
                  plans={allPlans}
                  onSelect={(date) => navigate(date === overview.today ? '/today' : `/day/${date}`)}
                />
                {settings?.showCalendarLegend && (
                  <ul className={styles.legend} aria-label="图例">
                    {overview.plans.map(({ planId }) => {
                      const plan = allPlans.find((item) => item.id === planId);
                      return (
                        plan && (
                          <li key={planId}>
                            <span
                              className={styles.legendDot}
                              style={{ background: planColorVar(plan.color) }}
                            />
                            {plan.name}
                          </li>
                        )
                      );
                    })}
                    <li>
                      <span
                        className={styles.legendDot}
                        style={{ background: 'var(--status-adjusted)' }}
                      />
                      有调整
                    </li>
                    <li className={styles.legendNote}>实心：已学 · 淡色：还没学</li>
                  </ul>
                )}
              </div>
              <MonthStats
                overview={overview}
                plans={allPlans}
                label={isCurrentMonth ? '本月' : `${overview.month}月`}
              />
            </section>
          )}
        </>
      )}

      <PlanSheet open={creating} onClose={() => setCreating(false)} />
    </div>
  );
}

/** 月历右边：这个月学了多久，各计划学了多久、完成了多少；只有一个计划时并进同一张卡片 */
function MonthStats({
  overview,
  plans,
  label,
}: {
  overview: MonthOverview;
  plans: PlanSummary[];
  label: string;
}) {
  const studied = overview.days.reduce((sum, cell) => sum + cell.studiedSeconds, 0);
  const rows = overview.plans.flatMap(({ planId, studiedSeconds, targetMinutes }) => {
    const plan = plans.find((item) => item.id === planId);
    return plan ? [{ plan, studiedSeconds, targetMinutes }] : [];
  });
  const single = rows.length === 1;

  return (
    <div className={styles.side}>
      <div className={styles.card}>
        <h2 className={styles.cardTitle}>{label}</h2>
        <p className={styles.total}>
          {formatHourMinute(studied)} <small>小时</small>
        </p>
        {single && <PlanFocus {...rows[0]} label={label} today={overview.today} />}
      </div>
      {rows.length > 1 && (
        <div className={styles.card}>
          <h2 className={styles.cardTitle}>各计划</h2>
          <ul className={styles.planList}>
            {rows.map(({ plan, studiedSeconds }) => (
              <PlanRow
                key={plan.id}
                plan={plan}
                meta={`${label} ${formatSeconds(studiedSeconds)} · `}
              />
            ))}
          </ul>
        </div>
      )}
    </div>
  );
}

/** 这个月只有一个计划时，在「本月」卡片里把它完整摊开：名称、目标、本月和总进度、每天约、期限 */
function PlanFocus({
  plan,
  studiedSeconds,
  targetMinutes,
  label,
  today,
}: {
  plan: PlanSummary;
  studiedSeconds: number;
  targetMinutes: number;
  label: string;
  today: string;
}) {
  const color = planColorVar(plan.color);
  const daysLeft = diffDays(today, plan.endDate);
  return (
    <div className={styles.focus} style={{ '--c': color } as CSSProperties}>
      <h3 className={styles.focusName}>
        <span className={styles.legendDot} />
        {plan.name}
      </h3>
      {plan.goal && <p className={styles.focusGoal}>{plan.goal}</p>}
      {targetMinutes > 0 && (
        <Meter
          label={`${label}目标 ${formatHours(targetMinutes)} 小时`}
          ratio={studiedSeconds / (targetMinutes * 60)}
        />
      )}
      <Meter
        label={`总共 ${formatHours(plan.studiedSeconds / 60)} / ${formatHours(plan.totalMinutes)} 小时`}
        ratio={plan.studiedSeconds / (plan.totalMinutes * 60)}
      />
      <dl className={styles.focusStats}>
        <div>
          <dt>每天约</dt>
          <dd>
            {formatMinutes(plan.studyDayCount > 0 ? plan.totalMinutes / plan.studyDayCount : 0)}
          </dd>
        </div>
        <div>
          <dt>{daysLeft >= 0 ? '还剩' : '已结束'}</dt>
          <dd>{Math.abs(daysLeft)} 天</dd>
        </div>
        <div className={styles.focusWide}>
          <dt>期限</dt>
          <dd>
            {formatShortDate(plan.startDate, today)} – {formatShortDate(plan.endDate, today)}
          </dd>
        </div>
      </dl>
    </div>
  );
}

/** 一行说明 + 百分比，下面一条进度 */
function Meter({ label, ratio }: { label: string; ratio: number }) {
  return (
    <div className={styles.meter}>
      <span>{label}</span>
      <b>{formatPercent(ratio)}</b>
      <i>
        <i style={{ width: `${Math.min(ratio, 1) * 100}%` }} />
      </i>
    </div>
  );
}

/** 一个计划：名字，下面是（这个月学了多久 ·）完成度 */
function PlanRow({ plan, meta = '' }: { plan: PlanSummary; meta?: string }) {
  return (
    <li className={styles.planRow}>
      <span className={styles.legendDot} style={{ background: planColorVar(plan.color) }} />
      <span className={blocks.rowMain}>
        <span className={blocks.rowTitle}>{plan.name}</span>
        <span className={blocks.rowMeta}>
          {meta}完成 {formatPercent(plan.studiedSeconds / (plan.totalMinutes * 60))}
        </span>
      </span>
    </li>
  );
}

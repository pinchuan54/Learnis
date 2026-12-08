import type { CSSProperties } from 'react';
import type { DayCell, MonthOverview, PlanSummary } from '../../api/types';
import { formatDayLabel, monthGrid, parseDateKey, WEEKDAY_SHORT } from '../../lib/dates';
import { formatHours, formatMinutes, formatSeconds } from '../../lib/format';
import { planColorVar } from '../../lib/planColors';
import styles from './MonthGrid.module.css';

/** 鼠标停在格子上时的明细：日期 + 每个计划的已学 / 目标 */
function cellTip(date: string, today: string, cell: DayCell | undefined, plans: PlanSummary[]) {
  const lines = (cell?.plans ?? []).map(({ planId, targetMinutes, studiedSeconds }) => {
    const name = plans.find((plan) => plan.id === planId)?.name ?? '已删除的计划';
    const target = targetMinutes > 0 ? ` / ${formatMinutes(targetMinutes)}` : '';
    return `${name}：${formatSeconds(studiedSeconds)}${target}`;
  });
  return [formatDayLabel(date, today), ...(lines.length > 0 ? lines : ['休息日'])].join('\n');
}

interface MonthGridProps {
  overview: MonthOverview;
  /** 含已归档的计划，用来取名字和颜色 */
  plans: PlanSummary[];
  onSelect: (date: string) => void;
}

/** 月历：每天一格，每个计划一段进度（实心是已学，淡色是还没学），下面是已学 / 目标 */
export function MonthGrid({ overview, plans, onSelect }: MonthGridProps) {
  const cells = new Map(overview.days.map((cell) => [cell.date, cell]));
  const days = monthGrid(overview.year, overview.month);
  const colorOf = (planId: number) =>
    planColorVar(plans.find((plan) => plan.id === planId)?.color ?? 'gray');

  return (
    <div className={styles.grid} role="grid" aria-label="月历">
      {WEEKDAY_SHORT.map((label, index) => (
        <div
          key={label}
          className={index >= 5 ? `${styles.weekday} ${styles.weekend}` : styles.weekday}
        >
          {label}
        </div>
      ))}
      {days.map((date) => {
        const { month, day } = parseDateKey(date);
        if (month !== overview.month) {
          return (
            <div key={date} className={`${styles.cell} ${styles.outside}`} aria-hidden="true">
              <span className={styles.number}>{day}</span>
            </div>
          );
        }

        const cell = cells.get(date);
        const status = cell?.status ?? 'rest';
        const tip = cellTip(date, overview.today, cell, plans);
        return (
          <button
            key={date}
            type="button"
            className={[styles.cell, styles[status], date === overview.today ? styles.today : '']
              .join(' ')
              .trim()}
            data-tip={tip}
            aria-label={tip.replaceAll('\n', '，')}
            onClick={() => onSelect(date)}
          >
            <span className={styles.top}>
              <span className={styles.number}>{day}</span>
              {cell?.adjusted && <span className={styles.adjusted} title="时长有调整" />}
            </span>
            {status !== 'rest' && cell && (
              <>
                <span className={styles.bar}>
                  {cell.plans
                    .filter((entry) => entry.targetMinutes > 0)
                    .map((entry) => (
                      <i
                        key={entry.planId}
                        style={
                          {
                            '--f': entry.targetMinutes,
                            '--c': colorOf(entry.planId),
                          } as CSSProperties
                        }
                      >
                        <b
                          style={{
                            width: `${Math.min(entry.studiedSeconds / (entry.targetMinutes * 60), 1) * 100}%`,
                          }}
                        />
                      </i>
                    ))}
                </span>
                <span className={styles.amount}>
                  {cell.targetMinutes > 0
                    ? `${formatHours(cell.studiedSeconds / 60)}/${formatHours(cell.targetMinutes)}h`
                    : `+${formatHours(cell.studiedSeconds / 60)}h`}
                </span>
              </>
            )}
          </button>
        );
      })}
    </div>
  );
}

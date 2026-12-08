import type { CSSProperties } from 'react';
import type { PlanSummary } from '../../api/types';
import { PencilIcon } from '../../components/icons';
import { Button } from '../../components/ui/Button';
import { ProgressRing } from '../../components/ui/ProgressRing';
import { addDays, formatShortDate } from '../../lib/dates';
import { formatHours, formatMinutes, formatPercent, formatSeconds } from '../../lib/format';
import { planColorVar } from '../../lib/planColors';
import { describeWeekdays } from '../../lib/weekdays';
import styles from './PlanCard.module.css';

interface PlanCardProps {
  plan: PlanSummary;
  today?: string;
  onEdit: () => void;
  onToggleArchive: () => void;
  onDelete: () => void;
}

export function PlanCard({ plan, today, onEdit, onToggleArchive, onDelete }: PlanCardProps) {
  const color = planColorVar(plan.color);
  const progress = plan.studiedSeconds / (plan.totalMinutes * 60);
  const daily = plan.studyDayCount > 0 ? plan.totalMinutes / plan.studyDayCount : 0;

  return (
    <article className={plan.archived ? `${styles.card} ${styles.archived}` : styles.card}>
      <div className={styles.top}>
        <div className={styles.heading}>
          <span className={styles.colorBar} style={{ background: color }} />
          <h3 className={styles.name}>{plan.name}</h3>
          {plan.goal && <p className={styles.goal}>{plan.goal}</p>}
        </div>
        <ProgressRing
          progress={progress}
          size={72}
          stroke={8}
          color={color}
          label={`已完成 ${formatPercent(progress)}`}
        >
          <span className={styles.percent}>{formatPercent(progress)}</span>
        </ProgressRing>
      </div>

      <div className={styles.body}>
        {!plan.archived && today && (
          <RecentDays
            seconds={plan.recentSeconds}
            dailySeconds={daily * 60}
            today={today}
            color={color}
          />
        )}

        <dl className={styles.stats}>
          <div>
            <dt>已学</dt>
            <dd>
              {formatHours(plan.studiedSeconds / 60)}
              <span className={styles.of}> / {formatHours(plan.totalMinutes)} 小时</span>
            </dd>
          </div>
          <div>
            <dt>期限</dt>
            <dd>
              {formatShortDate(plan.startDate, today)} – {formatShortDate(plan.endDate, today)}
            </dd>
          </div>
          <div>
            <dt>每天约</dt>
            <dd>{formatMinutes(daily)}</dd>
          </div>
          <div>
            <dt>学习日</dt>
            <dd>{describeWeekdays(plan.studyWeekdays)}</dd>
          </div>
        </dl>
      </div>

      <div className={styles.actions}>
        {!plan.archived && (
          <Button size="sm" onClick={onEdit}>
            <PencilIcon />
            编辑
          </Button>
        )}
        <Button size="sm" variant="plain" onClick={onToggleArchive}>
          {plan.archived ? '恢复' : '归档'}
        </Button>
        <Button size="sm" variant="danger" onClick={onDelete}>
          删除
        </Button>
      </div>
    </article>
  );
}

/**
 * 最近 14 天每天学了多少，按计划颜色；没学的那天只留一小截灰。
 * 高度相对这几天里最多的一天（至少按每天的计划时长算，学得少时柱子也矮），鼠标停上去看日期和时长
 */
function RecentDays({
  seconds,
  dailySeconds,
  today,
  color,
}: {
  seconds: number[];
  dailySeconds: number;
  today: string;
  color: string;
}) {
  const max = Math.max(...seconds, dailySeconds, 1);
  const average = seconds.reduce((sum, value) => sum + value, 0) / seconds.length;
  return (
    <div className={styles.recentBox}>
      <div className={styles.recent} style={{ '--c': color } as CSSProperties}>
        {seconds.map((value, index) => (
          <i
            key={index}
            className={value > 0 ? undefined : styles.zero}
            style={{ height: `${Math.max(8, (value / max) * 100)}%` }}
            data-tip={[
              formatShortDate(addDays(today, index - seconds.length + 1), today),
              value > 0 ? formatSeconds(value) : '没学',
            ].join('\n')}
          />
        ))}
      </div>
      <p className={styles.recentNote}>
        最近 {seconds.length} 天，平均每天 {formatSeconds(average)}
      </p>
    </div>
  );
}

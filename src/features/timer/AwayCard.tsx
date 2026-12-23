import { useId, useState } from 'react';
import { useAnswerAway, useAway, useClock, useSettings, useTimerStatus } from '../../api/hooks';
import { PauseIcon } from '../../components/icons';
import { Button } from '../../components/ui/Button';
import { useToast } from '../../components/ui/toast/ToastContext';
import { formatTimeOfDay } from '../../lib/dates';
import { formatMinutes } from '../../lib/format';
import styles from './ReminderCard.module.css';

/**
 * 离开卡片：离开电脑时计时已停在离开的那一刻，回来后在右下角问这段时间算不算学习。
 * 没有关闭按钮，不处理就保持暂停；直接开始计时当作扣除（后台收起卡片）。
 */
export function AwayCard() {
  const { data: away } = useAway();
  const { data: status } = useTimerStatus();
  const { data: clock } = useClock();
  const { data: settings } = useSettings();
  const answer = useAnswerAway();
  const toast = useToast();
  const titleId = useId();
  const textId = useId();
  // 点了之后立刻收起，不等后台刷新。按离开的时刻记：保留后同一次计时还可能再离开
  const [answered, setAnswered] = useState<number | null>(null);

  if (away == null || away.leftAt === answered || status?.running) return null;

  const respond = (keep: boolean) => {
    if (answer.isPending) return;
    setAnswered(away.leftAt);
    answer.mutate(
      { leftAt: away.leftAt, keep },
      {
        onError: (error) => {
          setAnswered(null);
          toast.error(error);
        },
      },
    );
  };

  const time = (ms: number) => formatTimeOfDay(ms, clock?.timezone ?? 'UTC');
  const left = time(away.leftAt);

  return (
    <section
      className={styles.card}
      role="alertdialog"
      aria-modal="false"
      aria-labelledby={titleId}
      aria-describedby={textId}
    >
      <div className={styles.header}>
        <span className={`${styles.badge} ${styles.paused}`} aria-hidden="true">
          <PauseIcon />
        </span>
        <h2 id={titleId} className={styles.title}>
          你离开了 {formatMinutes(Math.floor((away.backAt - away.leftAt) / 60_000))}
        </h2>
      </div>
      <p id={textId} className={styles.text}>
        {left}–{time(away.backAt)}，计时已在 {left} 暂停，要保留这段时间的计时吗？
      </p>
      {away.idle && <p className={styles.hint}>看网课时容易误判，可以在设置里调长时间或关闭</p>}
      <div className={styles.actions}>
        <Button size="sm" onClick={() => respond(false)}>
          {settings?.awayContinue === false ? '扣除并暂停' : '扣除'}
        </Button>
        <Button size="sm" variant="primary" onClick={() => respond(true)}>
          保留
        </Button>
      </div>
    </section>
  );
}

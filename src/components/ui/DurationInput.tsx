import { Fragment, type KeyboardEvent, useEffect, useLayoutEffect, useRef, useState } from 'react';
import { capMinutes, splitMinutes, toMinutes } from '../../lib/duration';
import { ClockIcon } from '../icons';
import styles from './DurationInput.module.css';
import { popoverPosition } from './popover';
import popover from './popover.module.css';
import { Wheel } from './Wheel';

/** 滚轮转到超过上限后，停这么久再收回上限 */
const SNAP_BACK_MS = 450;
const UNITS = ['小时', '分钟'] as const;
const STEPS = [60, 1] as const;

interface DurationInputProps {
  /** 总分钟数 */
  minutes: number;
  onChange: (minutes: number) => void;
  /** 上限（分钟） */
  max: number;
  /** 想填的时长超过上限，已按上限算 */
  onLimit?: () => void;
  ariaLabel: string;
}

/**
 * 「x 小时 y 分钟」输入：数字可以直接打，点开是滚轮。
 *
 * 正在编辑的内容放在 draft，原样显示、不改写；报告出去的始终是换算好、不超过上限的分钟数。
 * 编辑结束（离开输入框、滚轮停稳）时丢掉 draft，显示就变回整理好的样子。
 */
export function DurationInput({ minutes, onChange, max, onLimit, ariaLabel }: DurationInputProps) {
  const rootRef = useRef<HTMLDivElement>(null);
  const boxRef = useRef<HTMLDivElement>(null);
  const popoverRef = useRef<HTMLDivElement>(null);
  const snapTimer = useRef<number>(undefined);
  const [open, setOpen] = useState(false);
  const [draft, setDraft] = useState<{ parts: string[]; by: 'typing' | 'wheel' } | null>(null);

  const parts = draft?.parts ?? splitMinutes(minutes).map(String);
  const wheels = draft?.by === 'wheel' ? parts.map(Number) : splitMinutes(minutes);

  const finish = () => {
    window.clearTimeout(snapTimer.current);
    setDraft(null);
  };

  const type = (index: number, text: string) => {
    const typed = text.replace(/\D/g, '').slice(0, 5);
    const next = parts.map((part, i) => (i === index ? typed : part));
    const total = toMinutes(next);
    window.clearTimeout(snapTimer.current);
    setDraft({ parts: next, by: 'typing' });
    onChange(capMinutes(total, max));
    if (total > max) onLimit?.();
  };

  const spin = (index: number, value: number) => {
    const next = wheels.map((part, i) => (i === index ? value : part));
    const total = toMinutes(next);
    finish();
    onChange(capMinutes(total, max));
    if (total <= max) return;
    setDraft({ parts: next.map(String), by: 'wheel' });
    snapTimer.current = window.setTimeout(() => {
      setDraft(null);
      onLimit?.();
    }, SNAP_BACK_MS);
  };

  const handleKeyDown = (event: KeyboardEvent<HTMLInputElement>, index: number) => {
    if (event.key === 'ArrowUp' || event.key === 'ArrowDown') {
      event.preventDefault();
      finish();
      setOpen(true);
      const step = event.key === 'ArrowUp' ? STEPS[index] : -STEPS[index];
      onChange(capMinutes(minutes + step, max));
    } else if (open && (event.key === 'Escape' || event.key === 'Enter')) {
      // 只收起滚轮，不要把整个面板关掉 / 提交
      event.preventDefault();
      finish();
      setOpen(false);
    }
  };

  useEffect(() => () => window.clearTimeout(snapTimer.current), []);

  // 用滚轮或方向键改了数：重新全选，接着打字就是重打
  useLayoutEffect(() => {
    const active = document.activeElement;
    if (draft?.by !== 'typing' && active instanceof HTMLInputElement) {
      if (rootRef.current?.contains(active)) active.select();
    }
  }, [minutes, draft]);

  useLayoutEffect(() => {
    const layer = popoverRef.current;
    if (!open || !layer || !boxRef.current) return;
    layer.showPopover();
    const { top, left } = popoverPosition(boxRef.current, layer.offsetWidth, layer.offsetHeight);
    layer.style.top = `${top}px`;
    layer.style.left = `${left}px`;

    const close = () => setOpen(false);
    const closeOutside = (event: Event) => {
      if (!rootRef.current?.contains(event.target as Node)) close();
    };
    document.addEventListener('pointerdown', closeOutside, true);
    document.addEventListener('scroll', closeOutside, true);
    window.addEventListener('resize', close);
    return () => {
      document.removeEventListener('pointerdown', closeOutside, true);
      document.removeEventListener('scroll', closeOutside, true);
      window.removeEventListener('resize', close);
    };
  }, [open]);

  return (
    <div
      ref={rootRef}
      role="group"
      aria-label={ariaLabel}
      onBlur={(event) => {
        if (draft?.by === 'typing') finish();
        const next = event.relatedTarget;
        if (next && !event.currentTarget.contains(next)) setOpen(false);
      }}
    >
      <div
        ref={boxRef}
        className={styles.box}
        onMouseDown={(event) => {
          setOpen(true);
          // 点到数字以外的地方：选中离得近的那个数字；点到正在编辑的数字时照常移动光标
          const inputs = [...event.currentTarget.querySelectorAll('input')];
          if (event.target === document.activeElement) return;
          event.preventDefault();
          const distance = (input: Element) =>
            Math.abs(input.getBoundingClientRect().right - event.clientX);
          const near = inputs.reduce((a, b) => (distance(b) < distance(a) ? b : a));
          near.focus({ preventScroll: true });
          near.select();
        }}
      >
        {UNITS.map((unit, index) => (
          <Fragment key={unit}>
            <input
              className={styles.number}
              inputMode="numeric"
              autoComplete="off"
              aria-label={`${ariaLabel}（${unit}）`}
              style={{ width: `${Math.max(1, parts[index].length) + 0.8}ch` }}
              value={parts[index]}
              onFocus={(event) => event.currentTarget.select()}
              onChange={(event) => type(index, event.target.value)}
              onKeyDown={(event) => handleKeyDown(event, index)}
            />
            <span className={styles.unit}>{unit}</span>
          </Fragment>
        ))}
        <ClockIcon className={styles.icon} />
      </div>
      {open && (
        <div
          ref={popoverRef}
          popover="manual"
          className={popover.popover}
          // 点滚轮时焦点留在输入框里
          onMouseDown={(event) => event.preventDefault()}
        >
          <div className={styles.wheels}>
            <Wheel
              unit="小时"
              count={Math.floor(max / 60) + 1}
              value={wheels[0]}
              onChange={(value) => spin(0, value)}
            />
            <Wheel
              unit="分钟"
              count={60}
              loop
              value={wheels[1]}
              limit={max - wheels[0] * 60}
              onChange={(value) => spin(1, value)}
            />
          </div>
        </div>
      )}
    </div>
  );
}

import { useEffect, useId, useRef, useState } from 'react';
import { formatShortDate, WEEKDAY_SHORT, weekdayIndex } from '../../lib/dates';
import { CalendarIcon } from '../icons';
import forms from './forms.module.css';
import styles from './DatePicker.module.css';
import { MiniCalendar } from './MiniCalendar';
import { popoverPosition } from './popover';
import popover from './popover.module.css';

interface DatePickerProps {
  value: string | null;
  onChange: (date: string) => void;
  today: string;
  min?: string;
  max?: string;
  isDisabled?: (date: string) => boolean;
  placeholder?: string;
  ariaLabel?: string;
}

/** 小日历的大致尺寸，用于决定向下还是向上弹出 */
const POPOVER_HEIGHT = 330;
const POPOVER_WIDTH = 288;

/**
 * 日期选择：点击后弹出小日历。
 * 小日历用原生 popover 显示在最顶层，不会被面板的滚动区域截断；
 * 点击外部或按 Esc 自动关闭。
 */
export function DatePicker({
  value,
  onChange,
  today,
  min,
  max,
  isDisabled,
  placeholder = '选择日期',
  ariaLabel,
}: DatePickerProps) {
  const popoverId = `date-picker-${useId().replace(/[^a-zA-Z0-9-]/g, '')}`;
  const triggerRef = useRef<HTMLButtonElement>(null);
  const popoverRef = useRef<HTMLDivElement>(null);
  const [open, setOpen] = useState(false);
  const [position, setPosition] = useState({ top: 0, left: 0 });

  useEffect(() => {
    const layer = popoverRef.current;
    if (!layer) return;
    const handleBeforeToggle = (event: Event) => {
      if ((event as ToggleEvent).newState !== 'open' || !triggerRef.current) return;
      setPosition(popoverPosition(triggerRef.current, POPOVER_WIDTH, POPOVER_HEIGHT));
    };
    const handleToggle = (event: Event) => setOpen((event as ToggleEvent).newState === 'open');
    layer.addEventListener('beforetoggle', handleBeforeToggle);
    layer.addEventListener('toggle', handleToggle);
    return () => {
      layer.removeEventListener('beforetoggle', handleBeforeToggle);
      layer.removeEventListener('toggle', handleToggle);
    };
  }, []);

  return (
    <div className={styles.picker}>
      <button
        ref={triggerRef}
        type="button"
        className={`${forms.input} ${styles.trigger}`}
        aria-label={ariaLabel}
        aria-expanded={open}
        popoverTarget={popoverId}
      >
        <span className={value ? undefined : styles.placeholder}>
          {value
            ? `${formatShortDate(value, today)} 周${WEEKDAY_SHORT[weekdayIndex(value)]}`
            : placeholder}
        </span>
        <CalendarIcon className={styles.icon} />
      </button>
      <div
        ref={popoverRef}
        id={popoverId}
        popover="auto"
        className={popover.popover}
        style={position}
      >
        {open && (
          <MiniCalendar
            value={value}
            today={today}
            min={min}
            max={max}
            isDisabled={isDisabled}
            onChange={(date) => {
              onChange(date);
              popoverRef.current?.hidePopover();
            }}
          />
        )}
      </div>
    </div>
  );
}

import { type CSSProperties, type ReactNode, useState } from 'react';
import type { Settings } from '../../api/types';
import styles from './parts.module.css';

export type PageProps = { settings: Settings; save: (patch: Partial<Settings>) => void };

export function Section({
  title,
  text,
  children,
}: {
  title: string;
  text?: string;
  children: ReactNode;
}) {
  const id = `settings-${title}`;
  return (
    <section className={styles.section} aria-labelledby={id}>
      <div className={styles.sectionHeader}>
        <h2 id={id} className={styles.sectionTitle}>
          {title}
        </h2>
        {text && <p className={styles.sectionText}>{text}</p>}
      </div>
      {children}
    </section>
  );
}

export function SettingRow({
  title,
  hint,
  disabled,
  children,
}: {
  title: string;
  hint?: string;
  /** 当前用不上（例如和所选形态无关）时变淡 */
  disabled?: boolean;
  children: ReactNode;
}) {
  return (
    <li className={styles.settingRow} aria-disabled={disabled || undefined}>
      <div className={styles.settingText}>
        <span className={styles.settingTitle}>{title}</span>
        {hint && <span className={styles.settingHint}>{hint}</span>}
      </div>
      <div className={styles.control}>{children}</div>
    </li>
  );
}

/** 滑块：拖动时只改显示，松手再保存（外面换了值时整个重建，草稿随之清掉） */
export function RangeField({
  label,
  min,
  max,
  step = 5,
  value,
  format = (current) => `${current}%`,
  onPreview,
  onSave,
}: {
  label: string;
  min: number;
  max: number;
  step?: number;
  value: number;
  format?: (value: number) => string;
  onPreview?: (value: number) => void;
  onSave: (value: number) => void;
}) {
  const [draft, setDraft] = useState<number | null>(null);
  const current = draft ?? value;
  const commit = () => {
    if (draft !== null && draft !== value) onSave(draft);
  };
  return (
    <div className={styles.range}>
      <input
        type="range"
        min={min}
        max={max}
        step={step}
        value={current}
        aria-label={label}
        // 已填部分的长度
        style={{ '--p': `${((current - min) / (max - min)) * 100}%` } as CSSProperties}
        onChange={(event) => {
          const next = Number(event.target.value);
          setDraft(next);
          onPreview?.(next);
        }}
        onPointerUp={commit}
        onKeyUp={commit}
        onBlur={commit}
      />
      <span className={styles.rangeValue}>{format(current)}</span>
    </div>
  );
}

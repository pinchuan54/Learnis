import type { ShortfallDefault } from '../../api/types';
import { SegmentedControl } from '../../components/ui/SegmentedControl';
import { type PageProps, Section, SettingRow } from './parts';
import styles from './parts.module.css';

export function PlanSettings({ settings, save }: PageProps) {
  return (
    <Section title="没学够的时长" text="一天结束后，没完成的时长默认如何处理。">
      <ul className={styles.group}>
        <SettingRow title="默认处理方式" hint="挂起时会在月历和今天页面提醒你手动安排">
          <SegmentedControl<ShortfallDefault>
            ariaLabel="默认处理方式"
            options={[
              { value: 'suspend', label: '挂起等我处理' },
              { value: 'spread', label: '自动均分' },
              { value: 'nextDay', label: '自动加到下一天' },
            ]}
            value={settings.shortfallDefault}
            onChange={(shortfallDefault) => save({ shortfallDefault })}
          />
        </SettingRow>
      </ul>
    </Section>
  );
}

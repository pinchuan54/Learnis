import type { TimerDisplay } from '../../api/types';
import forms from '../../components/ui/forms.module.css';
import { SegmentedControl } from '../../components/ui/SegmentedControl';
import { Switch } from '../../components/ui/Switch';
import { chosenSkin, skinsFor } from '../../skin/skins';
import { HotkeyField } from './HotkeyField';
import { type PageProps, RangeField, Section, SettingRow } from './parts';
import styles from './parts.module.css';
import { SkinOptions } from './SkinOptions';

const LONG_SESSION_OPTIONS = [
  { value: 0, label: '不提醒' },
  { value: 60, label: '1 小时' },
  { value: 90, label: '1.5 小时' },
  { value: 120, label: '2 小时' },
  { value: 180, label: '3 小时' },
  { value: 240, label: '4 小时' },
];

export function TimerSettings({ settings, save }: PageProps) {
  const style = chosenSkin('main', settings.timerStyle);
  return (
    <>
      <Section title="计时器" text="计时页面默认的外观和行为，计时时也可以随时切换。">
        <ul className={styles.group}>
          <SettingRow title="默认外观">
            <SegmentedControl
              ariaLabel="默认外观"
              options={skinsFor('main')}
              value={style}
              onChange={(timerStyle) => save({ timerStyle })}
            />
          </SettingRow>
          <SkinOptions name={style} settings={settings} save={save} />
          <SettingRow title="默认显示">
            <SegmentedControl<TimerDisplay>
              ariaLabel="默认显示"
              options={[
                { value: 'countDown', label: '倒计时' },
                { value: 'countUp', label: '正计时' },
              ]}
              value={settings.timerDisplay}
              onChange={(timerDisplay) => save({ timerDisplay })}
            />
          </SettingRow>
          <SettingRow
            title="倒计时归零提醒"
            hint="今天的目标学完时提醒你，选择继续学习或暂停。计时不会自动停下，超出的部分用橙色标出"
          >
            <Switch
              label="倒计时归零提醒"
              checked={settings.countdownReminder}
              onChange={(countdownReminder) => save({ countdownReminder })}
            />
          </SettingRow>
          <SettingRow title="长时间计时提醒" hint="单次连续计时超过设定时长时提醒休息">
            <select
              className={`${forms.select} ${styles.select}`}
              value={settings.longSessionMinutes}
              aria-label="长时间计时提醒"
              onChange={(event) => save({ longSessionMinutes: Number(event.target.value) })}
            >
              {LONG_SESSION_OPTIONS.map((option) => (
                <option key={option.value} value={option.value}>
                  {option.label}
                </option>
              ))}
            </select>
          </SettingRow>
          <SettingRow
            title="离开时自动暂停"
            hint="计时中离开电脑，计时停在离开的那一刻；回来后选择这段时间保留还是扣除"
          >
            <Switch
              label="离开时自动暂停"
              checked={settings.awayPause}
              onChange={(awayPause) => save({ awayPause })}
            />
          </SettingRow>
          <SettingRow
            title="多久没动算离开"
            hint="键盘鼠标这么久没动就算离开，锁屏 1 分钟也算。常看网课可以调长"
            disabled={!settings.awayPause}
          >
            <RangeField
              key={settings.awayMinutes}
              label="多久没动算离开"
              min={3}
              max={60}
              step={1}
              value={settings.awayMinutes}
              format={(value) => `${value} 分钟`}
              onSave={(awayMinutes) => save({ awayMinutes })}
            />
          </SettingRow>
          {/* 睡眠、关机回来也弹离开卡片，不受「离开时自动暂停」管，所以不跟着它变淡 */}
          <SettingRow
            title="扣除后接着计时"
            hint="回来选「扣除」后从现在接着计时，关掉就保持暂停；睡眠、关机回来也一样"
          >
            <Switch
              label="扣除后接着计时"
              checked={settings.awayContinue}
              onChange={(awayContinue) => save({ awayContinue })}
            />
          </SettingRow>
        </ul>
      </Section>

      <Section title="快捷键" text="在 AE 等任何软件里都能用快捷键开始或暂停计时。">
        <ul className={styles.group}>
          <SettingRow title="开始 / 暂停计时" hint="作用于最近计时的计划；点击后按下新的组合键">
            <HotkeyField
              value={settings.toggleHotkey}
              onSave={(toggleHotkey) => save({ toggleHotkey })}
            />
          </SettingRow>
        </ul>
      </Section>
    </>
  );
}

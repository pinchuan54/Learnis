import { useAutostart, useClock, useSetAutostart, useTimezones } from '../../api/hooks';
import forms from '../../components/ui/forms.module.css';
import { Switch } from '../../components/ui/Switch';
import { useToast } from '../../components/ui/toast/ToastContext';
import { type PageProps, Section, SettingRow } from './parts';
import styles from './parts.module.css';

const COMMON_TIMEZONES = [
  'Asia/Shanghai',
  'Asia/Hong_Kong',
  'Asia/Taipei',
  'Asia/Tokyo',
  'Asia/Singapore',
  'Europe/London',
  'Europe/Berlin',
  'America/New_York',
  'America/Los_Angeles',
];

/** 关闭窗口后保留几分钟，空是一直保留 */
const KEEP_OPTIONS = [
  { value: 0, label: '马上释放' },
  { value: 5, label: '5 分钟' },
  { value: 10, label: '10 分钟' },
  { value: 30, label: '30 分钟' },
  { value: 60, label: '1 小时' },
  { value: '', label: '一直保留' },
];

export function GeneralSettings(props: PageProps) {
  return (
    <>
      <StartupSection {...props} />
      <TimezoneSection {...props} />
    </>
  );
}

/** 启动与窗口：开机自启（以系统登记为准）、静默启动、关闭到托盘、关闭后保留多久 */
function StartupSection({ settings, save }: PageProps) {
  const toast = useToast();
  const autostart = useAutostart();
  const setAutostart = useSetAutostart();
  // 切换过程中先显示目标状态，避免开关来回跳
  const autostartOn = setAutostart.isPending
    ? (setAutostart.variables ?? false)
    : (autostart.data ?? false);

  return (
    <Section title="启动与窗口" text="开机后自动运行，或者只在托盘里待命，随时用快捷键开始计时。">
      <ul className={styles.group}>
        <SettingRow
          title="开机自启"
          hint={autostart.isError ? '读取开机自启状态失败' : '登录系统后自动运行 Learnis'}
        >
          <Switch
            label="开机自启"
            checked={autostartOn}
            disabled={autostart.data === undefined || setAutostart.isPending}
            onChange={(enabled) => setAutostart.mutate(enabled, { onError: toast.error })}
          />
        </SettingRow>
        <SettingRow
          title="静默启动"
          hint="开机自启时不打开窗口，只在托盘运行；自己打开 Learnis 时照常显示窗口"
        >
          <Switch
            label="静默启动"
            checked={settings.silentStart}
            disabled={!autostartOn}
            onChange={(silentStart) => save({ silentStart })}
          />
        </SettingRow>
        <SettingRow
          title="启动时打开悬浮窗"
          hint="每次启动都打开悬浮窗；和静默启动一起打开，开机后只显示悬浮窗"
        >
          <Switch
            label="启动时打开悬浮窗"
            checked={settings.floatOnStart}
            onChange={(floatOnStart) => save({ floatOnStart })}
          />
        </SettingRow>
        <SettingRow
          title="关闭窗口时缩到托盘"
          hint="关闭后计时和快捷键仍然有效，从托盘图标可以重新打开"
        >
          <Switch
            label="关闭窗口时缩到托盘"
            checked={settings.closeToTray}
            onChange={(closeToTray) => save({ closeToTray })}
          />
        </SettingRow>
        <SettingRow
          title="关闭窗口后保留"
          hint="窗口先藏在后台，再打开更快；到时间没打开就释放，不再占内存"
        >
          <select
            className={`${forms.select} ${styles.select}`}
            value={settings.keepMinutes ?? ''}
            aria-label="关闭窗口后保留"
            onChange={({ target }) =>
              save({ keepMinutes: target.value === '' ? null : Number(target.value) })
            }
          >
            {KEEP_OPTIONS.map((option) => (
              <option key={option.value} value={option.value}>
                {option.label}
              </option>
            ))}
          </select>
        </SettingRow>
      </ul>
    </Section>
  );
}

function TimezoneSection({ settings, save }: PageProps) {
  const { data: clock } = useClock();
  const { data: zones } = useTimezones();
  const others = (zones ?? []).filter((zone) => !COMMON_TIMEZONES.includes(zone));

  return (
    <Section
      title="时区"
      text="决定「今天」是哪一天，日界线为所选时区的 0 点。系统时区和实际所在地不一致时可以在这里指定。"
    >
      <ul className={styles.group}>
        <SettingRow
          title="时区"
          hint={clock ? `当前使用 ${clock.timezone}，今天是 ${clock.today}` : undefined}
        >
          <select
            className={`${forms.select} ${styles.select} ${styles.wide}`}
            value={settings.timezone}
            aria-label="时区"
            onChange={(event) => save({ timezone: event.target.value })}
          >
            <option value="system">跟随系统</option>
            <optgroup label="常用">
              {COMMON_TIMEZONES.map((zone) => (
                <option key={zone} value={zone}>
                  {zone}
                </option>
              ))}
            </optgroup>
            <optgroup label="全部">
              {others.map((zone) => (
                <option key={zone} value={zone}>
                  {zone}
                </option>
              ))}
            </optgroup>
          </select>
        </SettingRow>
      </ul>
    </Section>
  );
}

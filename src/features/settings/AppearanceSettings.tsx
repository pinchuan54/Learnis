import type { WindowMaterial } from '../../api/types';
import { SegmentedControl } from '../../components/ui/SegmentedControl';
import { Switch } from '../../components/ui/Switch';
import { inTauri } from '../../lib/platform';
import type { ThemePreference } from '../../lib/theme';
import { rectCenter } from '../../lib/themeTransition';
import { useTheme } from '../../theme/ThemeContext';
import { useWindowMaterialOn } from '../../theme/useWindowMaterial';
import { type PageProps, RangeField, Section, SettingRow } from './parts';
import parts from './parts.module.css';
import styles from './AppearanceSettings.module.css';

const APPEARANCE_OPTIONS: { value: ThemePreference; label: string }[] = [
  { value: 'light', label: '浅色' },
  { value: 'dark', label: '深色' },
  { value: 'system', label: '跟随系统' },
];

export function AppearanceSettings({ settings, save }: PageProps) {
  const { preference, setPreference } = useTheme();
  return (
    <>
      <Section title="浅色与深色" text="选择浅色、深色，或跟随系统自动切换。">
        <div className={styles.appearance} role="radiogroup" aria-label="外观">
          {APPEARANCE_OPTIONS.map((option) => {
            const selected = preference === option.value;
            return (
              <button
                key={option.value}
                type="button"
                role="radio"
                aria-checked={selected}
                aria-label={option.label}
                className={selected ? `${styles.option} ${styles.selected}` : styles.option}
                onClick={(event) =>
                  // 新外观从被点卡片的中心以圆形展开
                  setPreference(
                    option.value,
                    rectCenter(event.currentTarget.getBoundingClientRect()),
                  )
                }
              >
                <AppearanceThumbnail variant={option.value} />
                <span className={styles.optionLabel}>{option.label}</span>
              </button>
            );
          })}
        </div>
      </Section>
      <WindowSection settings={settings} save={save} />
      <Section title="顶部导航" text="窗口顶部导航栏的显示方式。">
        <ul className={parts.group}>
          <SettingRow title="显示应用名称" hint="关闭后左上角只显示 Learnis 的标志">
            <Switch
              label="显示应用名称"
              checked={settings.showAppName}
              onChange={(showAppName) => save({ showAppName })}
            />
          </SettingRow>
        </ul>
      </Section>
      <Section title="月历" text="月历页面的显示方式。">
        <ul className={parts.group}>
          <SettingRow title="显示图例" hint="在月历下方说明各计划的颜色，以及实心和淡色的含义">
            <Switch
              label="显示图例"
              checked={settings.showCalendarLegend}
              onChange={(showCalendarLegend) => save({ showCalendarLegend })}
            />
          </SettingRow>
        </ul>
      </Section>
    </>
  );
}

const WINDOW_MATERIALS: { value: WindowMaterial; label: string }[] = [
  { value: 'mica', label: 'Mica' },
  { value: 'acrylic', label: 'Acrylic' },
  { value: 'none', label: '无' },
];

/** 窗口的材质和不透明度（#73、#78）；系统不支持时不透明度变淡 */
function WindowSection({ settings, save }: PageProps) {
  const on = useWindowMaterialOn();
  const system = settings.windowMaterial !== 'none';
  const solid = window.matchMedia('(prefers-reduced-transparency: reduce)').matches;
  const text = !on
    ? 'Mica 和 Acrylic 需要 Windows 11 22H2 或更新的版本，可以选「无」直接透出桌面。'
    : system && solid
      ? '系统的「透明效果」关着，Mica 和 Acrylic 是实色；选「无」可以直接透出桌面。'
      : '窗口背后透出多少桌面。';
  return (
    <Section title="窗口" text={text}>
      <ul className={parts.group}>
        <SettingRow
          title="材质"
          hint="Mica 取桌面壁纸的颜色，Acrylic 模糊窗口后面的内容，「无」不模糊、直接透出桌面"
          disabled={!inTauri}
        >
          <SegmentedControl<WindowMaterial>
            ariaLabel="材质"
            options={WINDOW_MATERIALS}
            value={settings.windowMaterial}
            onChange={(windowMaterial) => save({ windowMaterial })}
          />
        </SettingRow>
        <SettingRow title="不透明度" disabled={!on}>
          <RangeField
            key={settings.windowOpacity}
            label="不透明度"
            min={0}
            max={100}
            value={settings.windowOpacity}
            format={(value) => (value === 0 && system ? '默认' : `${value}%`)}
            // 拖动时直接预览，松手再保存
            onPreview={(value) =>
              document.documentElement.style.setProperty('--material-glass', `${1 - value / 100}`)
            }
            onSave={(windowOpacity) => save({ windowOpacity })}
          />
        </SettingRow>
      </ul>
    </Section>
  );
}

/** 外观选项的缩略图：一个迷你窗口，「跟随系统」左浅右深 */
function AppearanceThumbnail({ variant }: { variant: ThemePreference }) {
  const panes = variant === 'system' ? (['light', 'dark'] as const) : [variant];
  return (
    <span className={styles.thumbnail} aria-hidden="true">
      {panes.map((pane) => (
        <span key={pane} className={`${styles.pane} ${styles[pane]}`}>
          <span className={styles.miniNav} />
          <span className={styles.miniTitle} />
          <span className={styles.miniCard} />
        </span>
      ))}
    </span>
  );
}

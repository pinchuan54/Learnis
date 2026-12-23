import type { FloatSkin } from '../../api/types';
import { SegmentedControl } from '../../components/ui/SegmentedControl';
import { Switch } from '../../components/ui/Switch';
import { chosenSkin, skinsFor } from '../../skin/skins';
import { HotkeyField } from './HotkeyField';
import { type PageProps, RangeField, Section, SettingRow } from './parts';
import styles from './parts.module.css';
import { SkinOptions } from './SkinOptions';

const FLOAT_SKINS: { value: FloatSkin; label: string }[] = [
  { value: 'light', label: '白' },
  { value: 'dark', label: '黑' },
  { value: 'system', label: '跟随系统' },
];

export function FloatSettings({ settings, save }: PageProps) {
  const form = chosenSkin('float', settings.floatForm);
  return (
    <>
      <Section
        title="悬浮窗"
        text="在 AE 等软件里学习时，悬浮窗浮在最上面显示计时。鼠标停上去可以开始或暂停，按住拖动换位置，双击回到主窗口，右键有更多选项。"
      >
        <ul className={styles.group}>
          <SettingRow
            title="关掉主窗口时自动出现"
            hint="计时中把主窗口关到托盘或最小化，悬浮窗接着显示时间"
          >
            <Switch
              label="关掉主窗口时自动出现"
              checked={settings.floatAuto}
              onChange={(floatAuto) => save({ floatAuto })}
            />
          </SettingRow>
          <SettingRow
            title="显示 / 隐藏悬浮窗"
            hint="全局快捷键；顶栏右上角的按钮和托盘菜单也能打开。点击后按下新的组合键"
          >
            <HotkeyField
              value={settings.floatHotkey}
              onSave={(floatHotkey) => save({ floatHotkey })}
            />
          </SettingRow>
          <SettingRow title="锁定位置" hint="锁定后拖不动，防止误碰">
            <Switch
              label="锁定位置"
              checked={settings.floatLocked}
              onChange={(floatLocked) => save({ floatLocked })}
            />
          </SettingRow>
        </ul>
      </Section>

      <Section title="外观" text="形态、大小在悬浮窗的右键菜单里也能换。">
        <ul className={styles.group}>
          <SettingRow title="形态">
            <SegmentedControl
              ariaLabel="形态"
              options={skinsFor('float')}
              value={form}
              onChange={(floatForm) => save({ floatForm })}
            />
          </SettingRow>
          <SkinOptions name={form} settings={settings} save={save} />
          <SettingRow title="配色" hint="和 Learnis 的外观分开设置">
            <SegmentedControl<FloatSkin>
              ariaLabel="配色"
              options={FLOAT_SKINS}
              value={settings.floatSkin}
              onChange={(floatSkin) => save({ floatSkin })}
            />
          </SettingRow>
          <SettingRow title="大小" hint="也可以在悬浮窗上按住 Ctrl 滚动滚轮">
            <RangeField
              key={settings.floatScale}
              label="悬浮窗大小"
              min={80}
              max={200}
              value={settings.floatScale}
              onSave={(floatScale) => save({ floatScale })}
            />
          </SettingRow>
          <SettingRow
            title="悬停时显示拖角"
            hint="鼠标停在悬浮窗上时，角上出现一小段弧，拖它缩放；贴着的边不动"
          >
            <Switch
              label="悬停时显示拖角"
              checked={settings.floatGrip}
              onChange={(floatGrip) => save({ floatGrip })}
            />
          </SettingRow>
          <SettingRow title="不用时变淡" hint="鼠标离开一会儿后变成半透明">
            <Switch
              label="不用时变淡"
              checked={settings.floatDim}
              onChange={(floatDim) => save({ floatDim })}
            />
          </SettingRow>
        </ul>
      </Section>
    </>
  );
}

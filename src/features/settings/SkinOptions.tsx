import { SegmentedControl } from '../../components/ui/SegmentedControl';
import { Switch } from '../../components/ui/Switch';
import type { OptionValue } from '../../skin/format';
import { optionsOf, SKINS } from '../../skin/skins';
import { type PageProps, SettingRow } from './parts';

/** 皮肤自己的选项，一项一行，都写在皮肤的数据里（skins/） */
export function SkinOptions({ name, settings, save }: PageProps & { name: string }) {
  const skin = SKINS[name];
  const chosen = optionsOf(skin, settings.skinOptions);
  return Object.entries(skin.options ?? {}).map(([key, { label, hint, choices }]) => {
    const set = (value: OptionValue) => save({ skinOptions: { [key]: value } });
    return (
      <SettingRow key={key} title={label} hint={hint}>
        {choices ? (
          <SegmentedControl
            ariaLabel={label}
            options={choices.map(([value, label]) => ({ value, label }))}
            value={String(chosen[key])}
            onChange={set}
          />
        ) : (
          <Switch label={label} checked={chosen[key] === true} onChange={set} />
        )}
      </SettingRow>
    );
  });
}

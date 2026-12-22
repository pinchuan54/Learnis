import { Link, useParams } from 'react-router';
import { useSettings, useUpdateSettings } from '../api/hooks';
import type { Settings } from '../api/types';
import {
  FloatIcon,
  InfoIcon,
  PaletteIcon,
  SlidersIcon,
  StopwatchIcon,
  TargetIcon,
} from '../components/icons';
import { useToast } from '../components/ui/toast/ToastContext';
import { AboutSettings } from '../features/settings/AboutSettings';
import { AppearanceSettings } from '../features/settings/AppearanceSettings';
import { FloatSettings } from '../features/settings/FloatSettings';
import { GeneralSettings } from '../features/settings/GeneralSettings';
import { PlanSettings } from '../features/settings/PlanSettings';
import { TimerSettings } from '../features/settings/TimerSettings';
import page from '../styles/page.module.css';
import styles from './SettingsPage.module.css';

/** 设置分类：左侧导航的一项对应右侧一页，地址为 `/settings/<id>` */
const PAGES = [
  { id: 'general', label: '通用', Icon: SlidersIcon, Content: GeneralSettings },
  { id: 'appearance', label: '外观', Icon: PaletteIcon, Content: AppearanceSettings },
  { id: 'timer', label: '计时', Icon: StopwatchIcon, Content: TimerSettings },
  { id: 'float', label: '悬浮窗', Icon: FloatIcon, Content: FloatSettings },
  { id: 'plans', label: '计划', Icon: TargetIcon, Content: PlanSettings },
  { id: 'about', label: '关于', Icon: InfoIcon, Content: AboutSettings },
];

/** 设置页：左侧分类导航，右侧显示当前分类 */
export function SettingsPage() {
  const { section } = useParams();
  const { data: settings } = useSettings();
  const updateSettings = useUpdateSettings();
  const toast = useToast();
  const current = PAGES.find((item) => item.id === section) ?? PAGES[0];

  const save = (patch: Partial<Settings>) => updateSettings.mutate(patch, { onError: toast.error });

  return (
    <div className={`${page.page} ${styles.layout}`}>
      <nav className={styles.sidebar} aria-label="设置分类">
        {PAGES.map(({ id, label, Icon }) => (
          <Link
            key={id}
            to={`/settings/${id}`}
            replace
            aria-current={id === current.id ? 'page' : undefined}
            className={styles.navItem}
          >
            <Icon />
            {label}
          </Link>
        ))}
      </nav>
      <div key={current.id} className={page.pageIn}>
        <header className={page.header}>
          <h1 className={page.title}>{current.label}</h1>
        </header>
        {settings && <current.Content settings={settings} save={save} />}
      </div>
    </div>
  );
}

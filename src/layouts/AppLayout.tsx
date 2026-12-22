import { useRef } from 'react';
import { Outlet } from 'react-router';
import { useBackendSync } from '../api/useBackendSync';
import { AwayCard } from '../features/timer/AwayCard';
import { CountdownReminderCard } from '../features/timer/CountdownReminderCard';
import { useWindowVisible } from '../hooks/useWindowVisible';
import { useWindowMaterial } from '../theme/useWindowMaterial';
import styles from './AppLayout.module.css';
import { GlobalNav } from './GlobalNav';
import { useMainWindow } from './useMainWindow';

/** 应用外壳：顶部导航栏 + 滚动内容区（窗口底色是系统材质时，两者都透出材质） */
export function AppLayout() {
  useBackendSync();
  useWindowMaterial();
  useWindowVisible();
  const content = useRef<HTMLElement>(null);
  useMainWindow(content);

  return (
    <div className={styles.shell}>
      <GlobalNav />
      <main ref={content} className={styles.content}>
        <Outlet />
      </main>
      <CountdownReminderCard />
      <AwayCard />
    </div>
  );
}

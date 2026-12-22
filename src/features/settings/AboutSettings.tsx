import appIcon from '../../../src-tauri/icons/app-icon.svg';
import { api } from '../../api/client';
import type { UpdateInfo, UpdateProgress } from '../../api/types';
import { ArrowUpRightIcon, CheckIcon } from '../../components/icons';
import { Button } from '../../components/ui/Button';
import { useToast } from '../../components/ui/toast/ToastContext';
import { formatDisplayVersion } from '../../lib/version';
import { describeProgress } from '../update/progress';
import { useUpdater } from '../update/useUpdater';
import { SettingRow } from './parts';
import parts from './parts.module.css';
import styles from './AboutSettings.module.css';

export function AboutSettings() {
  const toast = useToast();
  const { state, check, install } = useUpdater(toast.error);
  const busy = state.phase === 'checking' || state.phase === 'installing';

  const openProjectPage = () => {
    api.openProjectPage().catch(toast.error);
  };

  const checkUpdate = async () => {
    const info = await check();
    if (info) toast.show(`发现新版本 ${formatDisplayVersion(info.version)}`);
  };

  return (
    <ul className={parts.group}>
      <li className={`${parts.settingRow} ${parts.appRow}`}>
        <div className={styles.appInfo}>
          <img className={styles.appIcon} src={appIcon} alt="" draggable={false} />
          <div className={parts.settingText}>
            <span className={styles.appName}>Learnis</span>
            <span className={parts.settingHint}>
              版本 {formatDisplayVersion(__APP_VERSION__)}
              {__BUILD_COMMIT__ && ` · ${__BUILD_COMMIT__}`}
              {state.phase === 'latest' && (
                <span className={styles.latest}>
                  <CheckIcon />
                  已是最新版本
                </span>
              )}
            </span>
          </div>
        </div>
        <div className={styles.appActions}>
          <Button onClick={() => void checkUpdate()} disabled={busy}>
            {state.phase === 'checking' ? '正在检查…' : '检查更新'}
          </Button>
          <Button onClick={openProjectPage}>
            项目地址
            <ArrowUpRightIcon />
          </Button>
        </div>
      </li>
      {(state.phase === 'available' || state.phase === 'installing') && (
        <UpdateRow
          info={state.info}
          installing={state.phase === 'installing'}
          progress={state.phase === 'installing' ? state.progress : null}
          onInstall={() => void install(state.info)}
        />
      )}
      <SettingRow title="贡献者">
        <span className={styles.value}>pinchuan54</span>
      </SettingRow>
    </ul>
  );
}

/** 发现新版本时显示：版本号、更新说明、立即更新与下载进度 */
function UpdateRow({
  info,
  installing,
  progress,
  onInstall,
}: {
  info: UpdateInfo;
  installing: boolean;
  progress: UpdateProgress | null;
  onInstall: () => void;
}) {
  const view = describeProgress(progress);
  return (
    <li className={`${parts.settingRow} ${parts.updateRow}`}>
      <div className={styles.updateText}>
        <span className={styles.updateTitle}>
          <span className={styles.badge}>新版本</span>
          Learnis {formatDisplayVersion(info.version)}
        </span>
        <span className={parts.settingHint}>
          更新时 Learnis 会关闭并自动重新打开，正在进行的计时不受影响
        </span>
        {info.notes && <p className={styles.notes}>{info.notes}</p>}
        {installing && (
          <div className={styles.progress}>
            <div
              className={styles.progressTrack}
              role="progressbar"
              aria-label="下载进度"
              aria-valuemin={0}
              aria-valuemax={100}
              aria-valuenow={view.ratio === null ? undefined : Math.round(view.ratio * 100)}
            >
              <div
                className={view.ratio === null ? styles.progressIndeterminate : styles.progressBar}
                style={view.ratio === null ? undefined : { width: `${view.ratio * 100}%` }}
              />
            </div>
            <span className={parts.settingHint}>{view.text}</span>
          </div>
        )}
      </div>
      <div className={parts.control}>
        <Button variant="primary" onClick={onInstall} disabled={installing}>
          {installing ? '正在更新…' : '立即更新'}
        </Button>
      </div>
    </li>
  );
}

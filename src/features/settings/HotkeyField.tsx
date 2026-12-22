import { useEffect, useState } from 'react';
import { Button } from '../../components/ui/Button';
import { hotkeyFromEvent } from './hotkey';
import styles from './parts.module.css';

export function HotkeyField({ value, onSave }: { value: string; onSave: (value: string) => void }) {
  const [recording, setRecording] = useState(false);

  useEffect(() => {
    if (!recording) return;
    const handleKey = (event: KeyboardEvent) => {
      event.preventDefault();
      event.stopPropagation();
      if (event.key === 'Escape') {
        setRecording(false);
        return;
      }
      const hotkey = hotkeyFromEvent(event);
      if (hotkey) {
        setRecording(false);
        if (hotkey !== value) onSave(hotkey);
      }
    };
    window.addEventListener('keydown', handleKey, true);
    return () => window.removeEventListener('keydown', handleKey, true);
  }, [recording, value, onSave]);

  return (
    <div className={styles.hotkey}>
      {recording ? (
        <span className={styles.recording}>请按下组合键…（Esc 取消）</span>
      ) : (
        <span className={styles.keys}>
          {value.split('+').map((part) => (
            <kbd key={part} className={styles.keycap}>
              {part}
            </kbd>
          ))}
        </span>
      )}
      <Button size="sm" onClick={() => setRecording((current) => !current)}>
        {recording ? '取消' : '修改'}
      </Button>
    </div>
  );
}

import { useEffect, useRef } from 'react';
import { readingOf } from '../../lib/reading';
import { readout } from '../../lib/readout';
import { SAMPLE_MS } from '../../skin/change';
import type { OptionValue } from '../../skin/format';
import { Player } from '../../skin/player';
import { optionsOf, SKINS, some } from '../../skin/skins';
import type { DialController, DialFrame } from './dial/controller';
import { fadeInText } from './dial/fadeInText';
import { listenGrips } from './dial/grips';
import { between, type Place, placeOf, rolling, SWITCH } from './dial/place';
import styles from './SkinTimer.module.css';

const DEFAULTS = {};

interface SkinTimerProps {
  name: string;
  /** 设置里存的皮肤选项 */
  saved?: Record<string, OptionValue>;
  controller: DialController;
}

/**
 * 今天页的计时器。样子由皮肤定；拖动的手感由 controller 算，这里每帧把算好的摆上去。
 * 平时走秒由浏览器播，只有拖动、切换正 / 倒计时的途中才逐帧画。
 */
export function SkinTimer({ name, saved = DEFAULTS, controller }: SkinTimerProps) {
  const rootRef = useRef<HTMLDivElement>(null);
  const faceRef = useRef<HTMLDivElement>(null);
  const labelRef = useRef<HTMLSpanElement>(null);
  const digitsRef = useRef<HTMLSpanElement>(null);
  const skin = SKINS[name];
  /** 皮肤里有能拖的数字，就不用在下面再写一遍 */
  const written = some(skin, (layer) => layer.show && layer.grab);

  useEffect(() => {
    const face = faceRef.current!;
    const stop = new AbortController();
    const rolls = some(skin, (layer) => layer.change?.each);
    controller.setRolling(rolls);
    let last: DialFrame | undefined;
    let place: Place;
    let digits = '';
    /** 正在切换正 / 倒计时：从哪走过来、什么时候开始的 */
    let turning: { from: Place; at: number } | null = null;
    /** 没人掌着时画面自己在走，算出现在走到哪 */
    const here = (t: number) => {
      if (turning) return place;
      const { running, learnedLive, learnedShown, ahead = [learnedShown] } = last!;
      const passed = t - last!.t;
      return placeOf({
        ...last!,
        learnedLive: learnedLive + (running ? passed / 1000 : 0),
        learnedShown: ahead[Math.round(passed / SAMPLE_MS)] ?? ahead.at(-1),
      });
    };
    const options = optionsOf(skin, saved);
    const colors = { accent: '', overtime: '', page: '', card: '' };
    const player = new Player(face, skin, {
      theme: 'light',
      colors,
      calm: matchMedia('(prefers-reduced-motion: reduce)').matches,
      exact: true,
      onGrab: listenGrips(face, name, controller, () => here(Date.now()), stop.signal),
    });

    const draw = (frame: DialFrame) => {
      const { t, display, targetSeconds, learnedLive, offset, running, owner, part } = frame;
      if (last && last.display !== display) turning = { from: here(t), at: t };
      last = frame;
      place = placeOf(frame);
      const since = turning ? (t - turning.at) / 1000 : SWITCH;
      if (turning && since < SWITCH) place = between(turning.from, place, since);
      else turning = null;

      const learned = Math.max(0, learnedLive + offset);
      // 和数字同一秒换
      const { label, over } = readout(display, targetSeconds, Math.floor(learned));
      const accent = over ? colors.overtime : colors.accent;
      const reading = readingOf(display, targetSeconds, learned, running, () => accent);
      const held = frame.mode !== 'idle' || turning !== null;
      const { ahead = [frame.learnedShown] } = frame;
      const track = turning
        ? [place]
        : ahead.map((learnedShown) => placeOf({ ...frame, learnedShown }));
      player.update(
        reading,
        { ...options, grab: owner === name ? (part ?? '') : '' },
        {
          ...(held && { turns: place.turns }),
          ...(rolls && { digits: rolling(track.map(({ reels }) => reels)) }),
        },
      );
      player.sleep(!frame.visible);

      rootRef.current!.classList.toggle(styles.over, over);
      fadeInText(labelRef.current, label + (written && !targetSeconds ? '（今天没有目标）' : ''));
      const { sign, hh, mm, ss } = reading.texts;
      if (digits !== (digits = `${sign}${hh}:${mm}:${ss}`)) {
        if (digitsRef.current) digitsRef.current.textContent = digits;
        face.ariaLabel = `${label} ${digits}`;
      }
      return turning !== null;
    };

    /** 用界面现在的颜色；换深浅色、换系统材质时马上重画 */
    const page = document.documentElement;
    const brush = document.createElement('canvas').getContext('2d')!;
    const dress = () => {
      const css = getComputedStyle(page);
      // 样式打包后可能写成 #fff、red，借画布换成皮肤认的六位写法
      const tone = (name: string) => {
        brush.fillStyle = css.getPropertyValue(name);
        return brush.fillStyle;
      };
      player.setup.theme = page.dataset.theme === 'dark' ? 'dark' : 'light';
      Object.assign(colors, {
        accent: tone('--color-accent'),
        overtime: tone('--status-overtime'),
        page: tone('--color-bg'),
        card: tone('--color-bg-elevated'),
      });
      // 要一帧新的：上一帧之后画面自己又走了一段，拿旧的重画会往回跳
      if (last) controller.tick(Date.now());
    };
    dress();
    const watch = new MutationObserver(dress);
    watch.observe(page, { attributeFilter: ['data-theme', 'data-material'] });
    const leave = controller.subscribe(draw);
    return () => {
      stop.abort();
      watch.disconnect();
      leave();
      player.destroy();
    };
  }, [controller, name, saved, skin, written]);

  const label = <span className={styles.label} ref={labelRef} />;
  return (
    <div className={styles.timer} ref={rootRef}>
      {written && label}
      <div
        className={styles.face}
        style={{ zoom: skin.main }}
        ref={faceRef}
        role={written ? 'group' : 'img'}
      />
      {!written && (
        <div className={styles.readout}>
          {label}
          <span className={styles.digits} ref={digitsRef} />
        </div>
      )}
    </div>
  );
}

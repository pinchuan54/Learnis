import {
  type CSSProperties,
  type MouseEvent,
  type PointerEvent,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
} from 'react';
import { api } from '../../api/client';
import type { FloatView } from '../../api/types';
import { GROWTH, resizeRatio } from './geometry';
import { DialTicks, FlipCard, PlayPause, Rolling } from './parts';
import { arcStyle, liquidShift } from './progress';
import { useFloatView } from './useFloatView';
import { useFlowSync } from './useFlowSync';
import { usePassthrough } from './usePassthrough';
import { usePlacement } from './usePlacement';

const EASE = 'cubic-bezier(0.22, 1, 0.36, 1)';
const SPRING = 'cubic-bezier(0.32, 1.28, 0.5, 1)';

/** 大小按 5% 一档，限制在 80% ~ 200% */
const clampScale = (value: number) => Math.round(Math.min(200, Math.max(80, value)) / 5) * 5;

/** 悬浮窗页面：显示什么由后端算好推过来，这里只管画。第一份到了才渲染，第一次出现就是最终的样子 */
export function FloatApp() {
  const view = useFloatView();
  return view && <FloatWidget view={view} />;
}

function FloatWidget({ view }: { view: FloatView }) {
  const root = useRef<HTMLDivElement>(null);
  const content = useRef<HTMLDivElement>(null);

  const { reading, skin: form, options } = view;
  const { texts, dir, progress, state } = reading;
  const { running, level } = state;
  const studied = Math.floor(reading.studied);

  // 拖角时先按拖到的大小显示，松手才保存；后端给出新的大小后就用后端的
  const [preview, setPreview] = useState<{ from: number; to: number; held: boolean } | null>(null);
  if (preview && !preview.held && preview.from !== view.scale) setPreview(null);
  const scale = preview?.to ?? view.scale;
  const growth = options.pin ? 0 : GROWTH[form] * (scale / 100);

  // 悬停意图：鼠标停 0.12 秒才展开，单纯掠过不触发；离开悬浮窗本身的形状（含拖角那一圈弧）才收回
  const [open, setOpen] = useState(false);
  const openTimer = useRef(0);
  const enter = () => {
    openTimer.current = window.setTimeout(() => setOpen(true), 120);
  };
  const leave = () => {
    window.clearTimeout(openTimer.current);
    setOpen(false);
  };

  // 出现动画：先停在起点（缩小、透明），窗口显示出来再播，不会先露出一帧完整的
  const appear = useRef<Animation | null>(null);
  useLayoutEffect(() => {
    const animation = content.current?.animate(
      [
        { transform: 'scale(0.6)', opacity: 0 },
        { transform: 'none', opacity: 1 },
      ],
      { duration: 380, easing: SPRING },
    );
    animation?.pause();
    appear.current = animation ?? null;
    return () => animation?.cancel();
  }, []);
  const onShown = () => {
    // 等窗口真正画出来再播
    requestAnimationFrame(() => requestAnimationFrame(() => appear.current?.play()));
  };
  const { placement, dragging, onPointerDown } = usePlacement(content, {
    growth,
    scale,
    open,
    locked: view.locked,
    onShown,
  });
  usePassthrough();

  const base = { seconds: reading.studied, at: view.at, running };
  useFlowSync(root, `${form}/${options.flow}/${dir}`, base, running);

  // 秒脉搏：每走一秒，极简的圆点、小圆表的整圈轻轻跳一下
  const pulse = running && options.flow === 'pulse';
  useEffect(() => {
    if (!pulse) return;
    const el = root.current?.querySelector(form === 'dial' ? '.c-ring' : '.btn-b');
    el?.animate([{ scale: form === 'dial' ? '1.07' : '1.8' }, { scale: '1' }], {
      duration: 520,
      easing: EASE,
    });
  }, [pulse, form, studied]);

  // 配色和 Learnis 的外观无关：白、黑，或跟随系统
  const theme = view.dark ? 'dark' : 'light';
  useLayoutEffect(() => {
    document.documentElement.dataset.theme = theme;
  }, [theme]);

  // 在悬浮窗上按住 Ctrl 滚动滚轮调大小，5% 一档
  useEffect(() => {
    const el = root.current;
    if (!el) return;
    const onWheel = (event: WheelEvent) => {
      if (!event.ctrlKey) return;
      event.preventDefault();
      void api.zoomFloat(-Math.sign(event.deltaY) * 5);
    };
    el.addEventListener('wheel', onWheel, { passive: false });
    return () => el.removeEventListener('wheel', onWheel);
  }, []);

  // 拖角：在贴边方向的对角，按住往外拉按比例缩放，贴着的边不动；松手保存
  const resize = useRef<{ sx: number; sy: number; s0: number; box: DOMRect } | null>(null);
  const onGripDown = (event: PointerEvent<HTMLSpanElement>) => {
    event.stopPropagation();
    event.currentTarget.setPointerCapture(event.pointerId);
    const box = content.current!.getBoundingClientRect();
    resize.current = { sx: event.screenX, sy: event.screenY, s0: scale, box };
  };
  const onGripMove = (event: PointerEvent<HTMLSpanElement>) => {
    const r = resize.current;
    if (!r) return;
    const ratio = resizeRatio(event.screenX - r.sx, event.screenY - r.sy, r.box, placement);
    setPreview({ from: view.scale, to: clampScale(r.s0 * ratio), held: true });
  };
  const onGripUp = () => {
    if (!resize.current) return;
    resize.current = null;
    setPreview((last) => last && { ...last, held: false });
    if (scale !== view.scale) void api.zoomFloat(scale - view.scale);
  };

  const onContextMenu = (event: MouseEvent) => {
    event.preventDefault();
    void api.showFloatMenu();
  };

  // 双击按钮以外的地方回到主窗口（悬浮窗照旧开着）
  const onDoubleClick = (event: MouseEvent) => {
    if (!(event.target as Element).closest('.tg, .grip')) void api.openMainWindow();
  };

  const classes = [
    'float',
    // 「时间在走」的动画挂在 flowing 上；由 useFlowSync 按秒数重新开始，这里一直带着，重新渲染不会丢
    'flowing',
    running && 'running',
    state.over && 'over',
    state.drain && 'drain',
    dir < 0 && 'down',
    open && 'open',
    options.pin && 'pin',
    form === 'flip' ? options.today && 'd-day-on' : !options.today && 'no-day',
    view.dim && 'dim',
    view.locked && 'locked',
    view.grip && 'has-grip',
    dragging && 'dragging',
    preview?.held && 'resizing',
  ];
  const label = running ? '暂停计时' : '开始计时';
  const onToggle = () => void api.toggleFloatTimer();
  const shift = liquidShift(progress, state.drain);
  const toggleButton = (className: string) => (
    <button type="button" className={`tg ${className}`} aria-label={label} onClick={onToggle}>
      <PlayPause />
    </button>
  );
  return (
    <div
      ref={root}
      className={classes.filter(Boolean).join(' ')}
      data-form={form}
      data-flow={options.flow}
      data-skin={theme}
      data-ax={placement.ax ?? 'center'}
      data-ay={placement.ay ?? 'center'}
      data-lv={level}
      // 垫着的是哪一轮：-1 是学满目标的计划色
      data-under={state.under ? (level > 1 ? level - 1 : -1) : 0}
      style={{ '--plan': reading.colors.plan } as CSSProperties}
      onContextMenu={onContextMenu}
    >
      <div ref={content} className="fa">
        <div className="fz" style={{ zoom: scale / 100 }}>
          <div
            className={`w w-${form === 'minimal' ? 'b' : form === 'flip' ? 'd' : 'c'}`}
            onPointerEnter={enter}
            onPointerLeave={leave}
            onPointerDown={onPointerDown}
            onDoubleClick={onDoubleClick}
          >
            {form === 'minimal' && (
              <>
                <span className="flow" aria-hidden="true">
                  <span className="under" />
                  <span className="tide" style={{ transform: shift }} />
                  <span className="ruler-win">
                    <span className="ruler" />
                    <span className="head" />
                  </span>
                  <span className="mtrack">
                    <span className="mline" />
                  </span>
                </span>
                {toggleButton('btn-b')}
                <Rolling className="w-time" text={texts.clock} dir={dir} />
              </>
            )}
            {form === 'flip' && (
              <>
                <span className="d-bar" aria-hidden="true">
                  <span className="d-day" style={{ transform: shift }} />
                </span>
                {toggleButton('btn-d')}
                {texts.sign && (
                  <span className="d-sign" aria-hidden="true">
                    {texts.sign}
                  </span>
                )}
                <FlipCard text={texts.h || '0'} reverse={dir < 0} hidden={!texts.h} />
                <FlipCard text={texts.mm} reverse={dir < 0} />
                <FlipCard text={texts.ss} reverse={dir < 0} />
              </>
            )}
            {form === 'dial' && (
              <>
                <svg className="c-ring" viewBox="0 0 56 56" aria-hidden="true">
                  <circle className="track" cx="28" cy="28" r="24" />
                  <circle
                    className="arc"
                    cx="28"
                    cy="28"
                    r="24"
                    pathLength={100}
                    style={arcStyle(progress, state.drain)}
                  />
                  <circle className="mring" cx="28" cy="28" r="19.6" />
                  <circle className="marc" cx="28" cy="28" r="19.6" pathLength={100} />
                  <DialTicks />
                  <line className="marker" x1="44.6" y1="28" x2="49.6" y2="28" />
                  <g className="orbit" style={{ transform: `rotate(${studied * 6}deg)` }}>
                    <circle className="sec" cx="52" cy="28" r="2.2" />
                  </g>
                </svg>
                <span className="c-face">
                  <Rolling className="w-time c-time" text={texts.hm} dir={dir} />
                  <Rolling className="w-time c-sec" text={texts.ss} dir={dir} />
                </span>
                {toggleButton('btn-c')}
              </>
            )}
            <span
              className="grip"
              aria-hidden="true"
              onPointerDown={onGripDown}
              onPointerMove={onGripMove}
              onPointerUp={onGripUp}
              onPointerCancel={onGripUp}
            />
          </div>
        </div>
      </div>
    </div>
  );
}

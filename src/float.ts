/**
 * 悬浮窗页面（float.html）。显示什么、窗口摆在哪、算点击还是拖动都由后端定（src-tauri/src/float/），
 * 长什么样由皮肤定（skins/）。这里接鼠标，并画皮肤以外的：拖角、不用时变淡、出现动画。
 *
 * 只有这么点事，不用 React。窗口关了页面就没了，所以监听都不用撤。
 */
import { listen } from '@tauri-apps/api/event';
import { api } from './api/client';
import type { FloatPart, FloatView } from './api/types';
import './float.css';
import { Player } from './skin/player';
import { chosenSkin, SKINS } from './skin/skins';
import './styles/tokens.css';

/** 鼠标停这么久（毫秒）才展开，单纯掠过不触发 */
const HOVER_MS = 120;
/** 在悬浮窗上按住 Ctrl 滚动滚轮，一格变多少（百分比） */
const ZOOM_STEP = 5;

const div = (className: string, ...children: Element[]) => {
  const el = document.createElement('div');
  el.className = className;
  el.append(...children);
  return el;
};
const root = document.getElementById('root')!;
/** 系统设了减弱动画 */
const calm = matchMedia('(prefers-reduced-motion: reduce)').matches;
const grip = div('grip');
/** 皮肤画在这里面。它自己没有框，鼠标碰没碰到只看画出来的形状和拖角 */
const shape = div('shape');
const zoom = div('zoom', shape);
const content = div('content', zoom);

let view: FloatView | undefined;
let player: Player;
let button: HTMLElement | undefined;

/* ---------- 画 ---------- */

/** 后端推来的内容：计时中每到整秒一份，有变化马上一份 */
function draw(next: FloatView) {
  const { skin, options, dark, scale, held } = next;
  const theme = dark ? 'dark' : 'light';
  const fresh = skin !== view?.skin;
  if (fresh) {
    if (view) player.destroy();
    root.append(content);
    player = new Player(shape, SKINS[chosenSkin('float', skin)], { theme, calm, onTap });
  }
  view = next;
  player.setup.theme = theme;
  player.update(next.reading, { ...options, ...hand });
  if (fresh) player.el.append(grip);
  if (button) button.ariaLabel = next.reading.state.running ? '暂停计时' : '开始计时';

  zoom.style.zoom = String(scale / 100);
  Object.assign(root.dataset, { theme, ax: next.ax ?? '', ay: next.ay ?? '', held: held ?? '' });
  root.classList.toggle('has-grip', next.grip);
  root.classList.toggle('dim', next.dim);
  if (held) grab();
  fit();
}

let fitted = '';
/** 展开时多大，交给后端摆窗口：窗口留足余量，悬停时不动。数字都一样宽，位数、选项、状态变了才重新量 */
function fit() {
  const { skin, options, reading } = view!;
  const digits = Object.values(reading.texts).map((text) => text.replace(/\d/g, '0'));
  const key = JSON.stringify([skin, options, reading.state, digits]);
  if (key === fitted) return;
  fitted = key;
  const { width, height, radius } = player.size({ open: true, pressed: false });
  root.style.setProperty('--r', `${radius}px`);
  grip.style.clipPath = gripArc(radius);
  void api.fitFloat({ width, height });
}

/** 拖角能按的只有看得见的那段弧：形状圆角外沿往外 4px 宽、20° ~ 70°，盖在悬浮窗上的部分剪掉 */
function gripArc(r: number) {
  const at = (radius: number, degrees: number) => {
    const angle = (degrees * Math.PI) / 180;
    return `${radius * Math.cos(angle)} ${radius * Math.sin(angle)}`;
  };
  const out = r + 4;
  return `path('M${at(r, 20)}L${at(out, 20)}A${out} ${out} 0 0 1 ${at(out, 70)}L${at(r, 70)}A${r} ${r} 0 0 0 ${at(r, 20)}Z')`;
}

/** 出现动画：先停在起点（缩小、透明），窗口显示出来再播，不会先露出一帧完整的 */
const appear = content.animate(
  [
    { transform: 'scale(0.6)', opacity: 0 },
    { transform: 'none', opacity: 1 },
  ],
  { duration: calm ? 0 : 380, easing: 'cubic-bezier(0.32, 1.28, 0.5, 1)' },
);
appear.pause();

/* ---------- 鼠标 ---------- */

/** 鼠标停在上面、按着按钮 */
const hand = { open: false, pressed: false };
function feel(change: Partial<typeof hand>) {
  Object.assign(hand, change);
  root.classList.toggle('open', hand.open);
  player.set(change);
}

function onTap(_action: 'toggle', el: HTMLElement) {
  button = el;
  el.role = 'button';
  el.classList.add('tap');
  // 鼠标点的由后端按按下和松手判断；读屏软件直接触发的点击没有按下的过程（detail 是 0）
  el.addEventListener('click', ({ detail }) => {
    if (detail === 0) void api.toggleFloatTimer();
  });
}

const within = (target: EventTarget | null, selector: string) =>
  target instanceof Element && target.closest(selector) !== null;
const partOf = (target: EventTarget | null): FloatPart =>
  within(target, '.tap') ? 'toggle' : within(target, '.grip') ? 'grip' : 'body';

let hovering = 0;
shape.addEventListener('pointerenter', () => {
  hovering = setTimeout(() => feel({ open: true }), HOVER_MS);
});
shape.addEventListener('pointerleave', () => {
  clearTimeout(hovering);
  feel({ open: false });
});

/** 正按着的指针 */
let pointer: number | null = null;
shape.addEventListener('pointerdown', ({ button, pointerId, target, clientX, clientY }) => {
  if (button !== 0) return;
  pointer = pointerId;
  const part = partOf(target);
  feel({ pressed: part === 'toggle' });
  const k = devicePixelRatio;
  void api.pressFloat(part, { x: clientX * k, y: clientY * k });
});
addEventListener('pointermove', () => {
  if (pointer !== null) void api.dragFloat();
});
for (const type of ['pointerup', 'pointercancel'] as const) {
  addEventListener(type, ({ clientX, clientY }) => {
    if (pointer === null) return;
    pointer = null;
    feel({ pressed: false });
    // 鼠标被别的程序抢走时不算点击
    const under = type === 'pointerup' ? document.elementFromPoint(clientX, clientY) : null;
    void api.releaseFloat(partOf(under));
  });
}
/** 真的拖起来了才捕获鼠标，移出窗口也收得到；单纯点一下，按钮照常有按下的样子 */
function grab() {
  if (pointer === null || player.el.hasPointerCapture(pointer)) return;
  feel({ pressed: false });
  try {
    player.el.setPointerCapture(pointer);
  } catch {
    // 刚好松手了：照样能拖，只是鼠标移出窗口时会断
  }
}

shape.addEventListener('dblclick', ({ target }) => {
  if (partOf(target) === 'body') void api.openMainWindow();
});
addEventListener('contextmenu', (event) => {
  event.preventDefault();
  void api.showFloatMenu();
});
addEventListener(
  'wheel',
  (event) => {
    if (!event.ctrlKey) return;
    event.preventDefault();
    void api.zoomFloat(-Math.sign(event.deltaY) * ZOOM_STEP);
  },
  { passive: false },
);

/* ---------- 点击穿透（#64） ---------- */

/**
 * 窗口比看得见的形状大一圈，鼠标在形状外面时打开穿透，点击直接落到下面的软件。
 * 穿透时页面收不到鼠标，后端把窗口里的鼠标位置发过来，回到形状上就关掉。
 * 一开始不知道鼠标在哪，先穿透。
 */
let through = false;
function passThrough(on: boolean) {
  if (on === through) return;
  through = on;
  void api.setFloatPassthrough(on);
}
passThrough(true);
// 按着键时（拖动、拖角缩放）不动，不然一出形状就断了
addEventListener('pointermove', ({ buttons, target }) => {
  if (!buttons) passThrough(!within(target, '.shape'));
});
addEventListener('pointerout', ({ buttons, relatedTarget }) => {
  if (!buttons && !relatedTarget) passThrough(true);
});

/* ---------- 后端发来的（事件名和 Rust 端 float::web 一致） ---------- */

const listening = [
  listen<FloatView>('float-view', ({ payload }) => draw(payload)),
  // 等窗口真正画出来再播
  listen('float-shown', () =>
    requestAnimationFrame(() => requestAnimationFrame(() => appear.play())),
  ),
  // 穿透时鼠标在窗口里的位置，物理像素
  listen<[number, number]>('float-cursor', ({ payload: [x, y] }) => {
    const k = devicePixelRatio;
    if (within(document.elementFromPoint(x / k, y / k), '.shape')) passThrough(false);
  }),
];
void Promise.all(listening).then(() => api.floatReady());

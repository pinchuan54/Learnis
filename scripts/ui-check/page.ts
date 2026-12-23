/** 打成一个脚本，在产品脚本之前注入页面：装好假时钟和假后端，收集报错，按场景操作。产品代码一行不改 */
import { mockIPC, mockWindows } from '@tauri-apps/api/mocks';
import { createBackend } from './backend';
import { play } from './clock';
import type { Scene } from './scenes';

declare global {
  interface Window {
    /** 由 index.mjs 在这个脚本前面写好 */
    uiScene: Scene;
    uiCheck: object;
  }
}

const scene = window.uiScene;
const errors: string[] = [];
console.error = (...args: unknown[]) => errors.push(args.join(' '));
window.addEventListener('unhandledrejection', ({ reason }) => console.error(reason));
window.addEventListener(
  'error',
  ({ message, target }) => console.error(message ?? `加载失败：${(target as Element).outerHTML}`),
  true,
);

const backend = createBackend(scene);
Object.assign(window, { isTauri: true });
mockWindows(scene.url === '/float.html' ? 'float' : 'main');
mockIPC(
  (command, args) => {
    if (backend[command]) return backend[command](args as never);
    console.error(`假后端没有这个命令：${command}`);
    throw new Error(command);
  },
  { shouldMockEvents: true },
);

localStorage.setItem('learnis.theme', scene.theme);
// 走时钟时全部透明，到截图的时刻才从头画一次：中途画过哪些帧看机器快慢，会在移动的边缘留下痕迹。
// 输入框的光标按真实时间闪，一直藏着
const sheet = new CSSStyleSheet();
sheet.replaceSync(`
  html, :modal, ::backdrop { opacity: 0 !important }
  * { caret-color: transparent !important }
`);
document.adoptedStyleSheets = [sheet];

const find = (what: string, element: Element | null | undefined) => {
  if (!element) throw new Error(`页面里找不到${what}`);
  return element as HTMLElement;
};

/** 用鼠标拖。事件的时间也要是假时钟的，拖得快慢会算进去 */
async function dragging({ from: [x, y], by: [dx, dy], drop }: NonNullable<Scene['drag']>) {
  await play(1000);
  // 按住的字可能滚走了，这时由外面一层接着收，和真的按住（指针捕获）一样
  const path: Element[] = [];
  for (let el = document.elementFromPoint(x, y); el; el = el.parentElement) path.push(el);
  const fire = (type: string, part: number) => {
    const at = { clientX: x + dx * part, clientY: y + dy * part };
    const event = new PointerEvent(type, { ...at, button: 0, bubbles: true, cancelable: true });
    Object.defineProperty(event, 'timeStamp', { value: performance.now() });
    path.find((el) => el.isConnected)!.dispatchEvent(event);
  };
  fire('pointerdown', 0);
  for (let i = 1; i <= 8; i++) {
    await play(1000 + i * 50);
    fire('pointermove', i / 8);
  }
  if (drop) fire('pointerup', 1);
}

let height = 0;

window.uiCheck = {
  /** 打开页面；返回窗口要加高多少才放得下内容、鼠标要停在哪 */
  async open() {
    if (document.readyState !== 'complete')
      await new Promise((done) => window.addEventListener('load', done, { once: true }));
    await play(100);
    const main = document.querySelector('main');
    const overflow = main && !scene.size ? main.scrollHeight - main.clientHeight : 0;
    height = window.innerHeight + overflow;
    const target = scene.hover && find(scene.hover, document.querySelector(scene.hover));
    const box = target && target.getBoundingClientRect();
    return { overflow, pointer: box && { x: box.x + box.width / 2, y: box.y + box.height / 2 } };
  },
  /** 点该点的按钮、拖该拖的地方，走到截图的时刻，返回报过的错 */
  async finish() {
    while (window.innerHeight < height - 1) await play(0); // 加高过一会儿才传到页面
    const { click, drag } = scene;
    if (drag) await dragging(drag);
    if (click) {
      const buttons = [...document.querySelectorAll('button')];
      find(
        `按钮「${click}」`,
        buttons.find((el) => el.textContent.includes(click)),
      ).click();
    }
    await play(scene.at ?? 1900);
    await Promise.all([...document.images].map((image) => image.decode()));
    sheet.deleteRule(0);
    await play(0);
    if (!document.getElementById('root')?.childElementCount) console.error('页面是空的');
    return errors;
  },
};

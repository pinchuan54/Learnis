/** 自己的无界面 Edge，用调试协议控制。和用户开着的 Edge、WebView2 互不相干 */
import { spawn } from 'node:child_process';
import process from 'node:process';

const EDGE =
  process.env.UI_CHECK_BROWSER ?? 'C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe';
const FLAGS = [
  '--headless=new',
  '--remote-debugging-port=0',
  '--edge-skip-compat-layer-relaunch', // 不带的话 Edge 可能重启自己，进程号就失效了
  '--no-first-run',
  '--disable-extensions',
  '--disable-sync',
  '--disable-background-networking',
  '--disable-component-update',
  '--disable-gpu', // 显卡画圆角、阴影时偶尔差 1 级，用处理器画每次都一样
  // Edge 会把每一页登记成 Alt+Tab 里的标签页，无界面时关掉也不注销，资源管理器里就一直留着一个隐形窗口（#136）
  '--disable-features=msWindowTabManagerPublic',
  '--force-color-profile=srgb',
  // 真的 1.75 倍缩放，和 175% 的屏幕一样按物理像素对齐；调试协议模拟的缩放会让边缘落在半个像素上
  '--force-device-scale-factor=1.75',
];
/** 窗口背景和产品一样是透明的；换成不透明的颜色，深色页面会被浏览器改成黑底 */
const TRANSPARENT = { r: 0, g: 0, b: 0, a: 0 };

/** 等 promise，超过 seconds 秒就报错 */
export function within(seconds, what, promise) {
  let timer;
  const late = new Promise((_, fail) => {
    timer = setTimeout(() => fail(new Error(`${what}超过 ${seconds} 秒`)), seconds * 1000);
  });
  return Promise.race([promise, late]).finally(() => clearTimeout(timer));
}

export async function launch(profile) {
  const child = spawn(EDGE, [...FLAGS, `--user-data-dir=${profile}`, 'about:blank'], {
    stdio: ['ignore', 'ignore', 'pipe'],
  });
  const exited = new Promise((done) => child.once('exit', done));
  process.once('exit', () => child.kill()); // 不管怎么结束，都不留下浏览器
  const ready = new Promise((done, fail) => {
    let log = '';
    child.stderr.on('data', (chunk) => {
      log += chunk;
      const found = /DevTools listening on (ws:\S+)/.exec(log);
      if (found) done(found[1]);
    });
    child.once('error', fail);
    child.once('exit', () => fail(new Error(`Edge 没有启动，可能上一次检查还没结束\n${log}`)));
  });
  const socket = new WebSocket(await within(15, '启动 Edge ', ready));
  await new Promise((done, fail) => {
    socket.onopen = done;
    socket.onerror = () => fail(new Error('连不上 Edge 的调试接口'));
  });

  const waiting = new Map();
  let lastId = 0;
  socket.onmessage = ({ data }) => {
    const { id, result, error } = JSON.parse(data);
    if (error) waiting.get(id)?.fail(new Error(error.message));
    else waiting.get(id)?.done(result);
    waiting.delete(id);
  };
  const send = (method, params = {}, sessionId = undefined) =>
    new Promise((done, fail) => {
      waiting.set(++lastId, { done, fail });
      socket.send(JSON.stringify({ id: lastId, method, params, sessionId }));
    });

  /** 开一个空白页。每页单独的 BrowserContext，本地存储互不影响 */
  async function open() {
    const { browserContextId } = await send('Target.createBrowserContext');
    const { targetId } = await send('Target.createTarget', {
      url: 'about:blank',
      browserContextId,
    });
    const { sessionId } = await send('Target.attachToTarget', { targetId, flatten: true });
    const call = (method, params) => send(method, params, sessionId);
    const run = async (expression) => {
      const options = { expression, awaitPromise: true, returnByValue: true };
      const { result, exceptionDetails: error } = await call('Runtime.evaluate', options);
      if (error) throw new Error(error.exception?.description ?? error.text);
      return result.value;
    };
    return { call, run, close: () => send('Target.disposeBrowserContext', { browserContextId }) };
  }

  async function close() {
    send('Browser.close').catch(() => {});
    await within(5, '关闭 Edge ', exited).catch(() => child.kill());
  }
  return { open, close };
}

/** 打开一个场景，走到固定的时刻截图，返回 PNG（base64） */
export async function shoot(edge, script, origin, scene) {
  const [width, height] = scene.size ?? [1200, 780];
  const page = await edge.open();
  const resize = (to) => {
    // 缩放填 0：不模拟，用浏览器真的缩放
    const metrics = { width, height: to, deviceScaleFactor: 0, mobile: false };
    return page.call('Emulation.setDeviceMetricsOverride', metrics);
  };
  try {
    const features = [
      { name: 'prefers-color-scheme', value: scene.theme },
      { name: 'prefers-reduced-motion', value: 'no-preference' },
      { name: 'prefers-reduced-transparency', value: 'no-preference' },
    ];
    const source = `window.uiScene = ${JSON.stringify(scene)};\n${script}`;
    await Promise.all([
      resize(height),
      page.call('Page.enable'),
      page.call('Page.addScriptToEvaluateOnNewDocument', { source }),
      page.call('Emulation.setEmulatedMedia', { features }),
      page.call('Emulation.setFocusEmulationEnabled', { enabled: true }),
      page.call('Emulation.setDefaultBackgroundColorOverride', { color: TRANSPARENT }),
    ]);
    await page.call('Page.navigate', { url: origin + scene.url });
    const { overflow, pointer } = await page.run('uiCheck.open()');
    if (overflow > 0 && !scene.size) await resize(height + overflow);
    if (pointer) await page.call('Input.dispatchMouseEvent', { type: 'mouseMoved', ...pointer });
    const errors = await page.run('uiCheck.finish()');
    if (errors.length) throw new Error([...new Set(errors)].join('\n'));
    return (await page.call('Page.captureScreenshot', { format: 'png' })).data;
  } finally {
    await page.close();
  }
}

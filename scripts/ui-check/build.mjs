/** 取出源码、构建、放到本机的临时地址上。构建结果只在内存里 */
import { execFileSync } from 'node:child_process';
import { mkdirSync } from 'node:fs';
import { readFile } from 'node:fs/promises';
import { createServer } from 'node:http';
import { extname, isAbsolute, join } from 'node:path';
import process from 'node:process';
import { build } from 'vite';

export const ROOT = join(import.meta.dirname, '../..');
/** 产物都放这里，git 已忽略 */
export const TARGET = join(ROOT, 'src-tauri/target/ui-check');
const TYPES = { '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css' };

/** 源码目录：绝对路径直接用；git 引用取出来，按提交号分目录，不会混进别的版本留下的文件 */
export function sourceOf(ref) {
  if (isAbsolute(ref)) return ref;
  const run = (command, args, options) =>
    execFileSync(command, args, { cwd: ROOT, maxBuffer: 2 ** 30, windowsHide: true, ...options });
  const commit = run('git', ['rev-parse', '--verify', `${ref}^{commit}`])
    .toString()
    .slice(0, 10);
  const dir = join(TARGET, commit);
  mkdirSync(dir, { recursive: true });
  run('tar', ['-xf', '-'], { cwd: dir, input: run('git', ['archive', '--format=tar', commit]) });
  return dir;
}

/** 用这份源码自己的 vite 配置构建，返回访问地址 */
export async function serve(dir) {
  process.env.TAURI_ENV_PLATFORM = 'windows';
  const { output } = await build({
    root: dir,
    configFile: join(dir, 'vite.config.ts'),
    logLevel: 'warn',
    build: { write: false },
  });
  const files = new Map(output.map((file) => [`/${file.fileName}`, file.code ?? file.source]));
  files.set('/', files.get('/index.html'));
  const server = createServer(async (request, response) => {
    const { pathname } = new URL(request.url, 'http://localhost');
    try {
      const body = files.get(pathname) ?? (await readFile(join(dir, 'public', pathname)));
      const type = TYPES[extname(pathname) || '.html'] ?? 'application/octet-stream';
      response.writeHead(200, { 'content-type': `${type}; charset=utf-8` }).end(body);
    } catch {
      response.writeHead(404).end();
    }
  });
  await new Promise((done) => server.listen(0, '127.0.0.1', done));
  server.unref();
  return `http://127.0.0.1:${server.address().port}`;
}

/** 注入页面的脚本：假时钟 + 假后端，打成一段 */
export async function pageScript() {
  const input = join(import.meta.dirname, 'page.ts');
  const { output } = await build({
    configFile: false,
    logLevel: 'warn',
    build: { write: false, rollupOptions: { input, output: { format: 'iife' } } },
  });
  return output[0].code;
}

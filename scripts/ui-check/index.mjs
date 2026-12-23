// 界面截图对比：把改动前、改动后两份代码各自构建出来，在同一个无界面浏览器里用同样的假数据、
// 同一时刻打开，逐像素比较，列出哪些画面变了。仓库里不存基准图，浏览器、字体更新不会误报。
//
//   npm run check:ui                     main 对 工作区
//   npm run check:ui -- <旧>             <旧> 对 工作区（分支、标签、提交，或者一份源码的绝对路径）
//   npm run check:ui -- <旧> <新>
//   npm run check:ui -- --only=悬浮窗    只看名字里有这些字的场景
//
// 要看哪些画面在 scenes.ts，一行一个，skins/ 里的皮肤自动列进来；假数据在 backend.ts。需要 Node 22.18 以上。

import { mkdirSync, readdirSync, readFileSync } from 'node:fs';
import { rm, writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import process from 'node:process';
import { parseArgs } from 'node:util';
import { pageScript, ROOT, serve, sourceOf, TARGET } from './build.mjs';
import { comparePixels } from './compare.mjs';
import { launch, shoot, within } from './edge.mjs';
import { scenesOf } from './scenes.ts';

const DIFF = join(TARGET, 'diff');
/** 同时开几个浏览器。一个浏览器里的页面共用一条画图线程，多开页面不会更快 */
const BROWSERS = 4;

const { values, positionals } = parseArgs({
  allowPositionals: true,
  options: { only: { type: 'string', default: '' } },
});
const refs = [positionals[0] ?? 'main', positionals[1] ?? ROOT];
const skins = readdirSync(join(ROOT, 'skins'))
  .filter((file) => file.endsWith('.json'))
  .map((file) => [file.slice(0, -5), JSON.parse(readFileSync(join(ROOT, 'skins', file), 'utf8'))]);
const queue = scenesOf(skins).filter((scene) => scene.name.includes(values.only));

async function main() {
  const total = queue.length;
  const seconds = () => `${performance.now() / 1000}`.slice(0, 4);
  console.log(`${refs.map((ref) => (ref === ROOT ? '工作区' : ref)).join(' 对 ')}，先构建两份代码`);
  mkdirSync(DIFF, { recursive: true });
  const builds = Promise.all([pageScript(), ...refs.map(sourceOf).map(serve)]);
  const [script, ...origins] = await within(60, '构建', builds);
  console.log(`${seconds()} 秒：构建完成，开始比较 ${total} 个场景`);

  let [changed, failed] = [0, 0];
  const check = async (edge, comparer, scene) => {
    const shots = await Promise.all(origins.map((origin) => shoot(edge, script, origin, scene)));
    const images = shots.map((shot) => JSON.stringify(shot));
    const { count, max, image } =
      shots[0] === shots[1] ? { count: 0 } : await comparer.run(`(${comparePixels})(${images})`);
    const file = join(DIFF, `${scene.name}.png`);
    if (!count) {
      await rm(file, { force: true }); // 以前留下的差异图过时了
      return '一致';
    }
    changed++;
    await writeFile(file, image, 'base64');
    return `${count} 个像素不同，最大差 ${max}：${file}`;
  };
  const work = async (_, i) => {
    const edge = await launch(join(TARGET, `edge-profile-${i}`));
    const comparer = await edge.open();
    for (let scene; (scene = queue.shift());) {
      const result = await within(30, '截图', check(edge, comparer, scene)).catch((error) => {
        failed++;
        return `失败：${error.message}`;
      });
      console.log(`${scene.name}  ${result}`);
    }
    await edge.close();
  };
  await Promise.all(Array.from({ length: BROWSERS }, work));

  const same = total - changed - failed;
  console.log(`\n${same} 个一致，${changed} 个有差别，${failed} 个失败，用时 ${seconds()} 秒`);
  if (changed) console.log('有差别不一定是错，看图（旧 | 新 | 差异）确认是不是想要的改动');
  if (changed + failed) process.exitCode = 1;
}

process.on('SIGINT', () => process.exit(130));
await within(180, '检查', main()).catch((error) => {
  process.stderr.write(`${error.message}\n`, () => process.exit(1));
});

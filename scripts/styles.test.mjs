import { readdirSync, readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { expect, it } from 'vitest';

// 类型检查看不到样式里的笔误：变量没定义，用到它的整条声明都不生效；样式名写错，类名变成 undefined
const files = readdirSync('src', { recursive: true })
  .filter((file) => /\.(css|tsx?)$/.test(file) && !file.endsWith('.test.ts'))
  .map((file) => ({ path: join('src', file), text: readFileSync(join('src', file), 'utf8') }));
const css = new Map(files.filter(({ path }) => path.endsWith('.css')).map((f) => [f.path, f.text]));
const code = files.filter(({ path }) => !css.has(path));

const matches = (text, pattern) => [...text.matchAll(pattern)].map((match) => match[1]);

it('用到的样式变量都有定义', () => {
  const styles = [...css.values()].join('\n');
  const scripts = code.map(({ text }) => text).join('\n');
  const defined = new Set([
    ...matches(styles, /(--[\w-]+)\s*:/g),
    // 由组件设置的：style={{ '--p': … }}、setProperty('--p', …)
    ...matches(scripts, /'(--[\w-]+)'/g),
  ]);
  const used = matches(styles + scripts, /var\((--[\w-]+)\)/g);
  expect(used.length).toBeGreaterThan(100);
  expect(used.filter((name) => !defined.has(name))).toEqual([]);
});

it('用到的样式名在对应的样式文件里都有', () => {
  const used = code.flatMap(({ path, text }) =>
    [...text.matchAll(/import (\w+) from '(.+\.module\.css)'/g)].flatMap(([, name, file]) =>
      matches(text, new RegExp(`\\b${name}\\.(?!module\\.css)(\\w+)`, 'g')).map((key) => ({
        sheet: join(dirname(path), file),
        key,
      })),
    ),
  );
  expect(used.length).toBeGreaterThan(100);
  const missing = used.filter(({ sheet, key }) => !new RegExp(`\\.${key}\\b`).test(css.get(sheet)));
  expect(missing.map(({ sheet, key }) => `${sheet} 没有 .${key}`)).toEqual([]);
});

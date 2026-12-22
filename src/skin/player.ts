/** 网页播放器：一个图层一个元素，状态变化用 CSS 过渡，跟着时间走的用 WAAPI。不依赖别的框架 */
import { Chars, curve, play } from './change';
import { css } from './color';
import { Flow } from './flow';
import type {
  Eased,
  Font,
  Layer,
  Look,
  Num,
  Paint,
  Reading,
  Show,
  Skin,
  Timing,
  Value,
} from './format';
import * as model from './model';
import type { State, Theme } from './model';

export interface Setup {
  theme: Theme;
  /** 减弱动画：样子直接换，不播过渡，也不一直转 */
  calm?: boolean;
  /** 建好能点的图层时告诉软件，由软件接鼠标和键盘 */
  onTap?: (action: NonNullable<Layer['tap']>, el: HTMLElement) => void;
}

/** 逻辑像素；radius 是圆角的半径 */
export interface Size {
  width: number;
  height: number;
  radius: number;
}

/** 一圈一圈走的动画；phase 是现在该走到这一圈的几成 */
interface Loop {
  key: string;
  run: Animation;
  phase: () => number;
}

/** 各图层共用的 */
interface Stage {
  skin: Skin;
  setup: Setup;
  reading: Reading;
  flow: Flow;
  /** null 就不开循环动画，摆到该在的位置 */
  loops: Set<Loop> | null;
}

const clock = () => performance.now() / 1000;

/** 用法：建好 → update 喂读数、set 改状态 → destroy。换了 theme 要 update 一次。元素是 el，整体缩放、摆在哪由软件加在它外面 */
export class Player {
  private readonly mount: HTMLElement;
  private readonly stage: Stage;
  private readonly state: State;
  private readonly tree: Layer;
  private root?: Item;
  private frame = 0;
  private touched = 0;

  constructor(mount: HTMLElement, skin: Skin, setup: Setup) {
    this.mount = mount;
    this.tree = model.expand(skin, skin.root);
    // 读数在第一次 update 时给，那之前什么都不画
    this.stage = {
      skin,
      setup,
      flow: new Flow(),
      loops: setup.calm ? null : new Set(),
    } as unknown as Stage;
    const defaults = Object.entries(skin.options ?? {}).map(([key, o]) => [key, o.default]);
    this.state = { open: false, pressed: false, ...Object.fromEntries(defaults) };
  }

  get el() {
    return this.root!.el;
  }

  set theme(theme: Theme) {
    this.stage.setup.theme = theme;
  }

  /** 新的读数：每走一秒、开始、暂停、改了已学时给一次。more 是顺便要改的状态，见 set */
  update(reading: Reading, more: State = {}) {
    const { stage, state, tree } = this;
    const { flow } = stage;
    const { running } = reading.state;
    const [now, first, toggled] = [clock(), !this.root, running !== state.running];
    // 改了已学、跨天才重新对表；正常走秒、开始、暂停都不打断
    const jumped = Math.abs(reading.studied - flow.seconds(now)) > 2;
    if (first || jumped) flow.jump(reading.studied, running, now);
    else if (toggled) flow.run(running, now);
    stage.reading = reading;
    Object.assign(state, model.facts(reading), more);
    if (first) {
      this.root = new Item(stage, tree, { root: true });
      this.mount.append(this.root.el);
    }
    this.apply(first);
    if (first) return;
    if (jumped) for (const loop of stage.loops ?? []) rewind(loop);
    if (jumped || toggled) this.drive(true);
  }

  /** 鼠标停上来（open）、按住（pressed）、皮肤的选项 */
  set(state: State) {
    Object.assign(this.state, state);
    if (this.root) this.apply(false);
  }

  private apply(first: boolean) {
    this.touched = clock();
    this.root!.apply(this.state, 'currentColor', first || Boolean(this.stage.setup.calm));
  }

  /** 循环动画的快慢跟着钟走：慢慢停下、慢慢动起来的途中每一帧调一次 */
  private drive = (start: boolean | number) => {
    const { flow, loops } = this.stage;
    if (!loops) return;
    cancelAnimationFrame(this.frame);
    if (start === true) for (const { run } of loops) run.play();
    else {
      const rate = flow.rate(clock());
      for (const { run } of loops) run.playbackRate = rate;
      if (rate === Number(this.state.running)) {
        if (!rate) for (const { run } of loops) run.pause();
        return;
      }
    }
    this.frame = requestAnimationFrame(this.drive);
  };

  /** 排好以后多大。给了 state 就是「要是这样」会多大，展开时变宽多少就是各量一次相减 */
  size(state: State = {}): Size {
    const root = new Item(
      { ...this.stage, setup: { theme: this.stage.setup.theme }, loops: null },
      this.tree,
      { root: true },
    );
    this.mount.append(root.el);
    root.apply({ ...this.state, ...state }, 'currentColor', true);
    Object.assign(root.el.style, { position: 'absolute', visibility: 'hidden' });
    const { width, height, borderTopLeftRadius: r } = getComputedStyle(root.el);
    root.el.remove();
    const half = Math.min(parseFloat(width), parseFloat(height)) / 2;
    const radius = r.endsWith('%') ? half : Math.min(half, parseFloat(r));
    return { width: parseFloat(width), height: parseFloat(height), radius };
  }

  /** 停在上一次 update / set 之后第 t 秒，截图对比用；停下以后就不再动了 */
  freeze(t: number) {
    cancelAnimationFrame(this.frame);
    const late = clock() - this.touched;
    for (const run of this.el.getAnimations({ subtree: true })) {
      const passed = run.startTime === null ? 0 : late;
      const at = Number(run.currentTime) + (t - passed) * run.playbackRate * 1000;
      run.pause();
      run.currentTime = at;
    }
  }

  destroy() {
    cancelAnimationFrame(this.frame);
    for (const { run } of this.stage.loops ?? []) run.cancel();
    this.root?.el.remove();
  }
}

/** 让循环动画回到现在该在的位置 */
function rewind({ run, phase }: Loop) {
  run.effect!.updateTiming({ iterationStart: phase() });
  run.currentTime = 0;
}

type Styles = Record<string, string>;
type Target = HTMLElement | SVGElement;
type Later = (target: Target, key: keyof Look, styles: Styles) => void;

const FAMILY: Record<Font['family'], string> = {
  display: 'var(--font-display)',
  body: 'var(--font-sans)',
};
const SIDES = ['left', 'right', 'top', 'bottom', 'width', 'height'] as const;
const OPPOSITE = { left: 'right', right: 'left' };
const COVER = 'position:absolute;inset:0;width:100%;height:100%;overflow:visible';
const px = (v: Num) => (typeof v === 'number' ? `${v}px` : v);
const svg = (tag: string) => document.createElementNS('http://www.w3.org/2000/svg', tag);
let gradients = 0;

/** 只有图形、和父层一样大的图层：可以和里面的图层合进一个 <svg>，几十根刻度不用摆几十个元素 */
function isArt(layer: Layer): boolean {
  const looks = [layer, ...(layer.when ?? []).map((rule) => rule.set)];
  const plain = looks.every(
    (l) =>
      !l.clip && !l.fade && !l.shadow && !l.box && (l.width ?? l.height ?? l.gap) === undefined,
  );
  const full = SIDES.slice(0, 4).every((side) => layer[side] === 0);
  const drawn = layer.path || layer.circle || (!layer.fill && layer.children?.length);
  const other = layer.text || layer.change || layer.tap;
  return Boolean(plain && full && drawn && !other && layer.children?.every(isArt));
}

/** 从外面带进来的：root 是最外层；row 父层在排队；show 显示哪个读数；turned 照样画很多份时转了多少度 */
interface Place {
  root?: boolean;
  row?: boolean;
  show?: Show;
  turned?: number;
  inArt?: boolean;
}

/** 一个图层 */
class Item {
  /** el 管位置和变形，body 是它的样子和里面的图层。要整层换字的才分开，换字时藏起 body */
  readonly el: HTMLElement;
  private readonly body: HTMLElement;
  private readonly stage: Stage;
  private readonly layer: Layer;
  private readonly place: Place;
  private readonly art: boolean;
  private readonly show?: Show;
  private readonly shape?: SVGElement;
  private readonly chars?: Chars;
  private readonly kids: Item[];
  private readonly loops = new Map<string, Loop>();
  private ink = '';
  private text = '';
  private gradient = '';

  constructor(stage: Stage, layer: Layer, place: Place) {
    const { change, text, tap, children = [] } = layer;
    [this.stage, this.layer, this.place] = [stage, layer, place];
    this.show = layer.show ?? place.show;
    this.art = isArt(layer);
    this.el = this.art
      ? (svg(place.inArt ? 'g' : 'svg') as unknown as HTMLElement)
      : document.createElement('div');
    this.body = this.el;
    if (change && !change.each) {
      this.body = document.createElement('div');
      this.el.append(this.body);
    }
    if (layer.path || layer.circle) {
      this.shape = svg(layer.path ? 'path' : 'circle');
      this.shape.setAttribute('pathLength', '100');
      this.shape.style.strokeLinejoin = 'round';
      if (this.art) this.el.append(this.shape);
      else {
        const picture = svg('svg');
        picture.setAttribute('style', COVER);
        picture.append(this.shape);
        this.body.append(picture);
      }
    }
    if (text && change?.each) {
      this.chars = new Chars(this.body, change, text.line ?? 1.3, text.lift ?? {});
    }
    const inside: Place = { row: layer.gap !== undefined, show: this.show, inArt: this.art };
    this.kids = children.flatMap((child) => {
      const [step, count] =
        child.repeat && 'count' in child.repeat
          ? [child.repeat.rotate, child.repeat.count]
          : [0, 1];
      return Array.from(
        { length: count },
        (_, i) => new Item(stage, child, { ...inside, turned: i * step }),
      );
    });
    this.body.append(...this.kids.map((kid) => kid.el));
    if (tap) stage.setup.onTap?.(tap, this.el);
  }

  apply(state: State, ink: string, first: boolean, gap = 0) {
    const { stage, layer, el, body, art } = this;
    const { reading, skin } = stage;
    const { theme } = stage.setup;
    const { change } = layer;
    const text = layer.text?.words ?? (this.show ? reading.texts[this.show] : '');
    const hidden =
      (layer.if && !model.holds(layer.if, state)) || (layer.show && !reading.texts[layer.show]);
    el.style.display = hidden ? 'none' : '';
    if (hidden) return;

    const { look, timing, eased } = model.resolve(skin, layer, state);
    // 整层换字：趁还是旧样子先留一份
    const turning = Boolean(change && !change.each && !first && this.text && text !== this.text);
    const before = turning ? (body.cloneNode(true) as HTMLElement) : null;

    /** 每个元素上哪些 CSS 属性要过渡 */
    const moving = new Map<Target, string[]>();
    const jobs: (() => void)[] = [];
    const later: Later = (target, key, styles) => {
      const [seconds, how, delay = 0]: Timing = timing(key);
      const list = moving.get(target) ?? [];
      for (const name of Object.keys(styles)) {
        const property = name.replace(/[A-Z]/g, (c) => `-${c.toLowerCase()}`);
        list.push(`${property} ${seconds}s ${curve(how)} ${delay}s`);
      }
      moving.set(target, list);
      jobs.push(() => Object.assign(target.style, styles));
    };
    this.ink = look.ink ?? ink;
    const color = (expr: string) =>
      css(expr.replace(/\bink\b/, this.ink), (name) => {
        if (name in reading.colors) return reading.colors[name as keyof typeof reading.colors];
        if (!(name in skin.colors)) throw new Error(`没有这个颜色：${name}`);
        return model.themed(skin.colors[name], theme);
      });

    /* 位置 */
    const tiled = Boolean(look.fill && layer.repeat && 'x' in layer.repeat);
    if (art) {
      if (el.tagName === 'svg') el.setAttribute('style', COVER);
    } else if (tiled) {
      Object.assign(el.style, { position: 'absolute', inset: '0' });
    } else {
      const free = SIDES.slice(0, 4).some((side) => look[side] !== undefined);
      Object.assign(el.style, {
        position: free ? 'absolute' : 'relative',
        boxSizing: 'border-box',
      });
      // 绝对定位的不能写：写了就按这一格的范围定位，会多缩进一个内边距
      if (!this.place.row && !free) el.style.gridArea = '1 / 1';
      if (this.place.root && look.width === undefined) el.style.width = 'max-content';
      for (const side of SIDES) {
        if (side in look)
          later(el, side, { [side]: look[side] === undefined ? '' : px(look[side]) });
      }
    }
    if ('after' in look) later(el, 'after', { marginRight: px((look.after ?? gap) - gap) });
    if (!layer.text && !art) {
      const row = look.gap !== undefined;
      Object.assign(body.style, {
        display: row ? 'flex' : 'grid',
        placeItems: row ? '' : 'center',
        alignItems: 'center',
      });
      if (row) later(body, 'gap', { columnGap: px(look.gap!) });
    }
    if ('pad' in look) {
      const [left, right] = look.pad ?? [0, 0];
      if (body !== el) body.style.boxSizing = 'border-box';
      later(body, 'pad', { paddingLeft: px(left), paddingRight: px(right) });
    }

    /* 样子 */
    const radius = look.radius ?? 0;
    const corners = Array.isArray(radius)
      ? radius.map(px).join(' ')
      : typeof radius === 'string'
        ? radius
        : px(radius);
    const fades = Object.entries(look.fade ?? {}).map(
      ([side, size]) =>
        `linear-gradient(to ${OPPOSITE[side as keyof typeof OPPOSITE]}, transparent, #000 ${px(size)})`,
    );
    const shadow = look.shadow ? model.themed(skin.shadows![look.shadow], theme) : [];
    if (this.shape) this.draw(this.shape, look, color, later, eased, shadow);
    else {
      if (tiled) this.tile(look, color);
      else if ('fill' in look) {
        const flat = typeof look.fill !== 'object';
        later(body, 'fill', {
          [flat ? 'backgroundColor' : 'backgroundImage']: look.fill
            ? this.paint(look.fill, color)
            : '',
        });
      }
      body.style.borderRadius = corners;
      if ('shadow' in look) {
        const drops = shadow.map(
          ([x, y, blur, spread, c]) => `${px(x)} ${px(y)} ${px(blur)} ${px(spread)} ${color(c)}`,
        );
        later(body, 'shadow', { boxShadow: drops.join(', ') || 'none' });
      }
    }
    if ('clip' in look) body.style.overflow = look.clip ? 'hidden' : '';
    if ('fade' in look)
      Object.assign(body.style, { maskImage: fades.join(', '), maskComposite: 'intersect' });
    // 写在外层：换字时旧画面、新画面都从这里继承，变色途中一起变
    if ('ink' in look) later(el, 'ink', { color: color('ink') });

    /* 动 */
    const { x = 0, y = 0, scale = 1, scaleX = 1, rotate = 0, opacity = 1 } = look;
    if (!this.place.root) {
      const [ox, oy] = look.origin ?? [0.5, 0.5];
      el.style.transformOrigin = `${ox * 100}% ${oy * 100}%`;
      if (el.tagName === 'g') el.style.transformBox = 'view-box';
    }
    const { turned = 0 } = this.place;
    const moves: [Eased, Value[], (values: Num[]) => Styles][] = [
      ['opacity', [opacity], ([v]) => ({ opacity: String(v) })],
      ['x', [x, y], ([a, b]) => ({ translate: `${px(a)} ${px(b)}` })],
      ['scale', [scale, scaleX], ([a, b]) => ({ scale: `${Number(a) * Number(b)} ${a}` })],
      ['rotate', [rotate], ([v]) => ({ rotate: `${Number(v) + turned}deg` })],
    ];
    for (const [key, values, render] of moves) {
      this.channel(
        key,
        el,
        values,
        later,
        key === 'x' ? eased('x') || eased('y') : eased(key),
        render,
      );
    }

    for (const [target, list] of moving) target.style.transition = first ? 'none' : list.join(', ');
    for (const job of jobs) job();

    /* 字 */
    if (layer.text) {
      const { size, line = 1.3 } = layer.text;
      const { family, weight, spacing = 0 } = { ...skin.font, ...layer.text };
      Object.assign(body.style, {
        font: `${weight} ${size}px/${line} ${FAMILY[family]}`,
        // 会变的数字一样宽，换字时旁边的才不会跳
        fontVariantNumeric: layer.text.words ? '' : 'tabular-nums',
        letterSpacing: `${spacing}em`,
        whiteSpace: 'nowrap',
      });
      if (this.chars) {
        body.style.display = 'inline-flex';
        this.chars.set(text, reading.dir, !first);
      } else body.textContent = text;
    }
    for (const kid of this.kids) kid.apply(state, this.ink, first, look.gap);
    if (before) {
      const copy = (which: 'old' | 'new') =>
        (which === 'old' ? before : body).cloneNode(true) as HTMLElement;
      play(el, body, change!, copy, reading.dir);
    }
    if (change?.rest === false) body.style.visibility = 'hidden';
    this.text = text;
  }

  /** 图形：路径或圆，填色、描边、只画一段 */
  private draw(
    shape: SVGElement,
    look: Look,
    color: (expr: string) => string,
    later: Later,
    eased: (key: keyof Look) => boolean,
    shadow: [x: number, y: number, blur: number, spread: number, c: string][],
  ) {
    const picture = shape.parentElement as unknown as SVGElement;
    if (look.path) {
      // 直接写在元素上的那份，给不认识 d 样式的浏览器用（它们变形时没有过渡）
      shape.setAttribute('d', look.path);
      later(shape, 'path', { d: `path('${look.path}')` });
      if (look.box) picture.setAttribute('viewBox', `0 0 ${look.box} ${look.box}`);
    } else {
      for (const c of ['cx', 'cy']) shape.setAttribute(c, '50%');
      later(shape, 'circle', { r: px(look.circle!) });
      Object.assign(shape.style, { transform: 'rotate(-90deg)', transformOrigin: '50% 50%' });
    }
    // 墨色直接继承，不另外过渡，变色时和字同步
    if (look.fill === 'ink') shape.style.fill = 'currentColor';
    else later(shape, 'fill', { fill: look.fill ? this.paint(look.fill, color) : 'none' });
    if ('stroke' in look) {
      if (look.stroke === 'ink') shape.style.stroke = 'currentColor';
      else later(shape, 'stroke', { stroke: look.stroke ? color(look.stroke) : 'none' });
      later(shape, 'thick', { strokeWidth: px(look.thick ?? 1) });
      shape.style.strokeLinecap = look.cap ?? 'butt';
    }
    if (look.trim) {
      this.channel('trim', shape, look.trim, later, eased('trim'), ([a, b]) => {
        const [from, to] = [Number(a) * 100, Number(b) * 100];
        // 一头顶到端点时，实线写成整条那么长再挪，端点的圆头才画得准
        const whole = from === 0 || to === 100;
        return {
          strokeDasharray: whole ? '100 100' : `${to - from} 200`,
          strokeDashoffset: `${from === 0 ? 100 - to : -from}`,
        };
      });
      const [a, b] = look.trim.map((v) => this.still(v));
      // 长度是 0 的一段，圆头还会剩一个点，所以淡掉
      const minute = look.trim.some((v) => typeof v === 'object' && 'by' in v && v.by === 'minute');
      later(shape, 'opacity', { strokeOpacity: a === b && !minute ? '0' : '1' });
    }
    const drops = shadow.map(
      ([x, y, blur, , c]) => `drop-shadow(${px(x)} ${px(y)} ${px(blur / 2)} ${color(c)})`,
    );
    if (drops.length) later(picture, 'shadow', { filter: drops.join(' ') });
  }

  /** 横着铺满父层的小方块：画成重复的背景，不真的摆几十个元素 */
  private tile(look: Look, color: (c: string) => string) {
    const step = Math.abs((this.layer.repeat as { x: number }).x);
    const c = color(look.fill as string);
    Object.assign(this.el.style, {
      background: `linear-gradient(to right, ${c} ${look.width}px, transparent ${look.width}px) right ${look.width}px bottom ${look.bottom}px / ${step}px ${look.height}px repeat-x`,
    });
  }

  private paint(paint: Paint, color: (c: string) => string): string {
    if (typeof paint === 'string') return color(paint);
    if (!this.shape) {
      const stops = paint.stops.map((stop) =>
        typeof stop === 'string' ? color(stop) : `${color(stop[1])} ${stop[0] * 100}%`,
      );
      const kind =
        paint.to === 'out' ? 'radial-gradient(closest-side' : 'linear-gradient(to bottom';
      return `${kind}, ${stops.join(', ')})`;
    }
    // 图形里的渐变要先放进 <svg>
    this.gradient ||= `skin-gradient-${++gradients}`;
    const node = svg(paint.to === 'out' ? 'radialGradient' : 'linearGradient');
    node.id = this.gradient;
    if (paint.to === 'bottom')
      for (const [k, v] of [
        ['x2', '0'],
        ['y2', '1'],
      ])
        node.setAttribute(k, v);
    paint.stops.forEach((stop, i) => {
      const [at, c] = typeof stop === 'string' ? [i / (paint.stops.length - 1), stop] : stop;
      const el = svg('stop');
      el.setAttribute('offset', String(at));
      el.style.stopColor = color(c);
      node.append(el);
    });
    const art = this.shape.parentElement!;
    art.querySelector(':scope > radialGradient, :scope > linearGradient')?.remove();
    art.prepend(node);
    return `url(#${this.gradient})`;
  }

  /** 会动的值现在是多少；一直转的取它起步时的样子 */
  private still(value: Value): Num {
    if (typeof value !== 'object') return value;
    if ('every' in value) return model.keyframes(value)[0][1];
    return model.sample(value, model.turn(value.by, this.stage.reading));
  }

  /** 一组会动的值放到一个 CSS 属性上：跟着时间走的开循环动画，别的直接写上去 */
  private channel(
    key: Eased,
    target: Target,
    values: Value[],
    later: Later,
    written: boolean,
    render: (values: Num[]) => Styles,
  ) {
    const { stage } = this;
    const { reading, flow, loops } = stage;
    const running = this.loops.get(key);
    const stop = () => {
      if (!running) return;
      running.run.cancel();
      loops!.delete(running);
      this.loops.delete(key);
    };
    const looping = values.find(
      (v) => typeof v === 'object' && ('every' in v || v.by === 'minute'),
    );
    if (!loops || !looping || typeof looping !== 'object') {
      stop();
      const styles = render(values.map((value) => this.still(value)));
      // 跟着读数一格一格走的，没写明过渡就直接到位
      if (values.some((v) => typeof v === 'object') && !written)
        Object.assign(target.style, styles);
      else later(target, key, styles);
      return;
    }
    const every = 'every' in looping ? looping.every : 60;
    const back = !('every' in looping) && reading.dir < 0;
    const frames = model.keyframes(looping).map(([offset, v]) => ({
      offset,
      easing: curve('ease' in looping ? looping.ease : 'linear'),
      ...asTransform(render(values.map((value) => (value === looping ? v : this.still(value))))),
    }));
    if (frames.at(-1)!.offset < 1) frames.push({ ...frames.at(-1)!, offset: 1 });
    const id = JSON.stringify([frames, every, back]);
    if (running?.key === id) return;
    stop();
    const phase = () => {
      const { reading } = stage;
      const ahead = flow.seconds(clock());
      const at =
        'every' in looping ? ahead : reading.seconds + reading.dir * (ahead - reading.studied);
      return back ? 1 - model.fraction(at / every) : model.fraction(at / every);
    };
    const run = target.animate(frames, {
      duration: every * 1000,
      iterations: Infinity,
      direction: back ? 'reverse' : 'normal',
      iterationStart: phase(),
    });
    run.playbackRate = flow.rate(clock());
    if (!run.playbackRate) run.pause();
    const loop = { key: id, run, phase };
    loops.add(loop);
    this.loops.set(key, loop);
  }
}

/** 循环动画写成 transform：图形层（<g>）上的 rotate、translate 属性不会交给合成线程，会一直占着主线程重画 */
const asTransform = ({ translate, scale, rotate, ...rest }: Styles) => {
  const list = [
    translate && `translate(${translate.replace(' ', ', ')})`,
    rotate && `rotate(${rotate})`,
    scale && `scale(${scale.replace(' ', ', ')})`,
  ].filter(Boolean);
  return list.length ? { transform: list.join(' ') } : rest;
};

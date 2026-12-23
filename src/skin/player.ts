/** 网页播放器：一个图层一个元素，状态变化用 CSS 过渡，跟着时间走的用 WAAPI。不依赖别的框架 */
import { Chars, curve, play, type Rolling } from './change';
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
  /** 建好能点、能拖的图层时告诉软件，由软件接鼠标和键盘 */
  onTap?: (action: NonNullable<Layer['tap']>, el: HTMLElement) => void;
  onGrab?: (layer: Layer, el: HTMLElement) => void;
  /** 界面自己的颜色，盖掉皮肤里同名的 */
  colors?: Record<string, string>;
  /** 和读数分秒不差，开始、暂停马上见效；不写就像唱片机，慢慢动起来、慢慢停住 */
  exact?: boolean;
}

/** 拖动、切换正 / 倒计时的途中，由软件逐帧说走到哪。没给的照常自己走 */
export interface Held {
  /** 各走到一圈的几成 */
  turns?: Record<model.Period, number>;
  /** 时、分、秒一共六位，从高到低 */
  digits?: Rolling[];
}

/** 逻辑像素；radius 是圆角的半径 */
export interface Size {
  width: number;
  height: number;
  radius: number;
}

/** 一圈一圈走的动画；flow 是它跟着哪口钟，phase 是现在该走到这一圈的几成 */
interface Loop {
  key: string;
  run: Animation;
  flow: Flow;
  phase: () => number;
}

/** 各图层共用的 */
interface Stage {
  skin: Skin;
  setup: Setup;
  reading: Reading;
  held: Held;
  /** 慢慢起停的钟，和跟数字分秒不差的钟（每秒一下的用它） */
  flow: Flow;
  beat: Flow;
  /** null 就不开循环动画，摆到该在的位置 */
  loops: Set<Loop> | null;
  /** 跟着读数一格一格走的，状态没变时只重写这几处 */
  steps: (() => void)[];
  /** 皮肤用到了哪些读数 */
  shown: Set<Show>;
}

const clock = () => performance.now() / 1000;

/** 用法：建好 → update 喂读数、set 改状态 → destroy。换了 setup 要 update 一次。元素是 el，整体缩放、摆在哪由软件加在它外面 */
export class Player {
  readonly setup: Setup;
  private readonly mount: HTMLElement;
  private readonly stage: Stage;
  private readonly state: State;
  private readonly tree: Layer;
  private root?: Item;
  private drawn = '';
  private frame = 0;
  private asleep = false;

  constructor(mount: HTMLElement, skin: Skin, setup: Setup) {
    [this.mount, this.setup] = [mount, setup];
    this.tree = model.expand(skin, skin.root);
    // 读数在第一次 update 时给，那之前什么都不画
    this.stage = {
      skin,
      setup,
      held: {},
      flow: new Flow(),
      beat: new Flow(),
      loops: setup.calm ? null : new Set(),
      steps: [],
      shown: new Set(),
    } as unknown as Stage;
    const defaults = Object.entries(skin.options ?? {}).map(([key, o]) => [key, o.default]);
    this.state = { open: false, pressed: false, grab: '', ...Object.fromEntries(defaults) };
  }

  get el() {
    return this.root!.el;
  }

  /** 新的读数：每走一秒、开始、暂停、改了已学时给一次，拖动时每帧一次。more 是顺便要改的状态，见 set */
  update(reading: Reading, more: State = {}, held: Held = {}) {
    const { stage, state, tree, setup } = this;
    const { flow, beat, shown } = stage;
    const { running } = reading.state;
    const [now, first, toggled] = [clock(), !this.root, running !== state.running];
    const released = Boolean(stage.held.turns) && !held.turns;
    const off = (clock: Flow) => Math.abs(reading.studied - clock.seconds(now));
    const struck = first || released || toggled || off(beat) > 0.05;
    if (struck) beat.jump(reading.studied, running, now);
    // 改了已学、跨天才重新对表；正常走秒、开始、暂停都不打断
    const jumped = setup.exact ? struck : first || released || off(flow) > 2;
    if (jumped) flow.jump(reading.studied, running, now);
    else if (toggled) flow.run(running, now);
    Object.assign(stage, { reading, held });
    Object.assign(state, model.facts(reading), more);
    if (first) {
      this.root = new Item(stage, tree, { root: true });
      this.mount.append(this.root.el);
    }
    const { texts, colors, heading } = reading;
    const drawn = JSON.stringify([
      [...shown].map((show) => texts[show]),
      [state, colors, setup, heading, Object.keys(held)],
    ]);
    if (drawn === this.drawn) for (const step of stage.steps) step();
    else this.apply(first);
    this.drawn = drawn;
    if (first) return;
    for (const loop of stage.loops ?? []) if (loop.flow === beat ? struck : jumped) rewind(loop);
    if (struck || jumped) this.drive();
  }

  /** 窗口看不见时循环动画先停着，不白占显卡；再看见时接上现在的时刻 */
  sleep(on: boolean) {
    if (this.asleep === on) return;
    this.asleep = on;
    if (!on) for (const loop of this.stage.loops ?? []) rewind(loop);
    this.drive();
  }

  /** 鼠标停上来（open）、按住（pressed）、正在拖哪个（grab）、皮肤的选项 */
  set(state: State) {
    Object.assign(this.state, state);
    if (this.root) this.apply(false);
  }

  private apply(first: boolean) {
    this.stage.steps = [];
    this.root!.apply(this.state, 'currentColor', first || Boolean(this.setup.calm));
  }

  /** 循环动画的快慢跟着钟走：慢慢停下、慢慢动起来的途中每一帧调一次 */
  private drive = () => {
    const { stage, asleep } = this;
    if (!stage.loops) return;
    cancelAnimationFrame(this.frame);
    const now = clock();
    for (const { run, flow } of stage.loops) {
      const rate = asleep ? 0 : flow.rate(now);
      run.playbackRate = rate;
      if (rate) run.play();
      else run.pause();
    }
    const steady = stage.flow.rate(now) === Number(this.state.running);
    if (!steady && !asleep) this.frame = requestAnimationFrame(this.drive);
  };

  /** 排好以后多大。给了 state 就是「要是这样」会多大，展开时变宽多少就是各量一次相减 */
  size(state: State = {}): Size {
    const root = new Item(
      { ...this.stage, setup: { theme: this.setup.theme }, held: {}, loops: null, steps: [] },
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
/** 每个读数写到第几位：时两位、分两位、秒两位 */
const PLACES: Record<Show, number> = { clock: 6, ss: 6, hm: 4, mm: 4, hh: 2, h: 2, sign: 0 };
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
  const other = layer.text || layer.change || layer.tap || layer.grab;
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
    if (this.show && (text || layer.show)) stage.shown.add(this.show);
    if (tap) stage.setup.onTap?.(tap, this.el);
    if (layer.grab) stage.setup.onGrab?.(layer, this.el);
  }

  apply(state: State, ink: string, first: boolean, gap = 0) {
    const { stage, layer, el, body, art } = this;
    const { reading, skin } = stage;
    const { theme, colors } = stage.setup;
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
        if (colors && name in colors) return colors[name];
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
        const hold = () => this.chars!.hold(text, stage.held.digits!.slice(0, PLACES[this.show!]));
        if (stage.held.digits) this.follow(hold, true);
        else this.chars.set(text, reading.dir, !first);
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

  /** 状态没变时，每来一份读数只做这些；now 是现在也做一次 */
  private follow(write: () => void, now: boolean) {
    this.stage.steps.push(write);
    if (now) write();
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
      // 长度是 0 的一段，圆头还会剩一个点，所以淡掉
      const minute = look.trim.some((v) => typeof v === 'object' && 'by' in v && v.by === 'minute');
      const seen = () => {
        const [a, b] = look.trim!.map((v) => this.still(v));
        return { strokeOpacity: a === b && !minute ? '0' : '1' };
      };
      later(shape, 'opacity', seen());
      this.follow(() => Object.assign(shape.style, seen()), false);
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

  /** 会动的值现在是多少；隔几秒来一遍的取它收住时的样子 */
  private still(value: Value): Num {
    if (typeof value !== 'object') return value;
    if ('every' in value) return model.keyframes(value).at(-1)![1];
    const { held, reading } = this.stage;
    const { by } = value;
    const turn = by === 'progress' ? reading.progress : held.turns?.[by];
    return model.sample(value, turn ?? model.turn(by, reading));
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
    const { reading, loops, held } = stage;
    const here = () => render(values.map((value) => this.still(value)));
    const running = this.loops.get(key);
    const stop = () => {
      if (!running) return;
      running.run.cancel();
      loops!.delete(running);
      this.loops.delete(key);
    };
    const looping = values.find(
      (v) => typeof v === 'object' && ('every' in v || (v.by === 'minute' && !held.turns)),
    );
    if (!loops || !looping || typeof looping !== 'object') {
      stop();
      const moves = values.some((v) => typeof v === 'object');
      // 跟着读数一格一格走的，没写明过渡就直接到位；拖动时要跟手，也不过渡
      const direct = moves && (!written || Boolean(held.turns));
      if (!direct) later(target, key, here());
      if (moves) this.follow(() => Object.assign(target.style, here()), direct);
      return;
    }
    const every = 'every' in looping ? looping.every : 60;
    const back = !('every' in looping) && reading.heading < 0;
    const frames = model.keyframes(looping).map(([offset, v]) => ({
      offset,
      easing: curve('ease' in looping ? looping.ease : 'linear'),
      ...asTransform(render(values.map((value) => (value === looping ? v : this.still(value))))),
    }));
    if (frames.at(-1)!.offset < 1) frames.push({ ...frames.at(-1)!, offset: 1 });
    const id = JSON.stringify([frames, every, back]);
    if (running?.key === id) return;
    stop();
    // 停着时写在别的属性上的要清掉，不然和动画叠在一起
    for (const name of Object.keys(here())) target.style[name as 'rotate'] = '';
    // 每秒一下的和数字同时换秒；周期带小数的对不上整秒，从出现这一刻算起
    const flow = every === 1 ? stage.beat : stage.flow;
    const since = every % 1 ? flow.seconds(clock()) : 0;
    const phase = () => {
      const { seconds, heading, studied } = stage.reading;
      const ahead = flow.seconds(clock());
      const at = 'every' in looping ? ahead - since : seconds + heading * (ahead - studied);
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
    const loop = { key: id, run, flow, phase };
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

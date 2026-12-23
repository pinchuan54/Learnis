/**
 * 计时器皮肤的格式（第 1 版）。一份皮肤是一个 JSON，各个平台的播放器读同一份。
 *
 * 皮肤只写「有哪些图层、各自跟着什么动」。显示几、什么时候变橙、什么时候加「+」由软件决定，
 * 算好的读数（Reading）交给播放器，皮肤里不写这些规则。
 *
 * 长度的单位是逻辑像素（屏幕缩放 100% 时的一个像素），角度是度，时间是秒。
 */

/* ---------- 软件给皮肤的 ---------- */

/** 读数的名字：整段时间、时:分、两位的时、时（不到一小时是空的）、分、秒、前面的「+」 */
export type Show = 'clock' | 'hm' | 'hh' | 'h' | 'mm' | 'ss' | 'sign';
/** 表上能拖着调的三样 */
export type Unit = 'hour' | 'minute' | 'second';

/** 每走一秒、或者有变化时软件给一份。数都可以带小数；字段和后端的 float/reading.rs 一致 */
export interface Reading {
  /** 空的不显示，也不占地方 */
  texts: Record<Show, string>;
  /** 今天已学多少秒，一直在变大 */
  studied: number;
  /** 表上的秒数，和它接下来变大（1）还是变小（-1），指针、刻度照着走 */
  seconds: number;
  heading: 1 | -1;
  /** 换字往哪边滚。只有倒计时减到 0 的那一秒和 heading 不同：数字是减下来的，接下来往上加 */
  dir: 1 | -1;
  /** 今天的进度，0 ~ 1 */
  progress: number;
  state: {
    running: boolean;
    over: boolean;
    drain: boolean;
    under: boolean;
    level: number;
  };
  /** #rrggbb。计划色、当前强调色（学过目标后一轮比一轮深）、垫在下面的上一轮的颜色 */
  colors: Record<'plan' | 'accent' | 'under', string>;
}

/* ---------- 皮肤 ---------- */

/** 分浅色、深色两套的值；两套一样就只写一个 */
export type Themed<T> = T | { light: T; dark: T };

export interface Skin {
  format: 1;
  /** 设置和菜单里显示的名字 */
  name: string;
  /** 列出来时排在第几（0 ~ 255），没写的排在后面 */
  order?: number;
  /** 能用在主窗口：放大几倍 */
  main?: number;
  /** 能用在悬浮窗：按写的大小显示 */
  float?: boolean;
  font: Font;
  /** 这个皮肤自己的选项，设置页按它列出来；当前选中的值能写进条件。几个皮肤用同一个名字，就共用一个值 */
  options?: Record<string, SkinOption>;
  /** 叫 page、card 的是页面和卡片的底色，主窗口会换成界面现在的 */
  colors: Record<string, Themed<Color>>;
  shadows?: Record<string, Themed<Shadow[]>>;
  /** 过渡的快慢。look（颜色、透明度、投影）和 move（位置、大小、变形）是默认的两种，其余的按名字用 */
  timings: Record<string, Timing>;
  /** 用好几次的图层，起个名字，用 use 引用 */
  parts?: Record<string, Layer>;
  root: Layer;
}

export type OptionValue = boolean | string;
/** 开关；写了 choices 就是几个里选一个，每个写值和名字 */
export interface SkinOption {
  label: string;
  hint?: string;
  default: OptionValue;
  choices?: [value: string, label: string][];
}

/** display 是软件显示时间用的字体，body 是正文字体；spacing 是字距，几个字宽 */
export interface Font {
  family: 'display' | 'body';
  weight: number;
  spacing?: number;
}

/** `名字或 #rrggbb [不透明度%] [on 名字或 #rrggbb]`，如 `accent 20% on bg`；ink 是所在图层的墨色 */
export type Color = string;
/** 纯色，或渐变：to 是往哪边（out 从中心往外），stops 从头到尾均分，也可以写 [位置, 颜色] */
export type Paint = Color | { to: 'bottom' | 'out'; stops: (Color | [at: number, Color])[] };
/** 横移、下移、模糊、外扩、颜色 */
export type Shadow = [x: number, y: number, blur: number, spread: number, Color];
/** 快慢曲线：匀速、慢起慢停的两种，或自己写贝塞尔曲线的两个控制点 */
export type Curve = 'linear' | 'ease' | 'inOut' | [x1: number, y1: number, x2: number, y2: number];
export type Timing = [seconds: number, Curve, delay?: number];

/**
 * 什么时候：`open|pin`、`!running&!open`、`flow=ruler`。& 比 | 先算，! 是不。能用的名字：
 * running 在计时；open 鼠标停在上面；pressed 按着按钮；over 学过目标了；drain 进度是剩下的那一段；
 * under 下面垫着上一轮；level=0 ~ 3 第几轮；grab=hour / minute / second 正在拖哪个；
 * 读数的名字（这段字不是空的）；皮肤自己的选项。
 */
export type Condition = string;

/** 定值；带 % 的按自己的宽高算 */
export type Num = number | `${number}%`;
/** 途中的几个值：均分，或写明 [走到几成, 值] */
export type Keys = (Num | [at: number, Num])[];
/**
 * 会动的值：
 * - by：跟着表上的数走。minute 一分钟走完一遍，hour 一小时，halfday 十二小时，progress 今天的进度。
 *   倒计时数字往回走，跟着它的也往回走。不写 keys 就是 0 到 1；
 * - every：每隔几秒从头来一遍，只在计时的时候走，永远往前。写 1 的和数字同时换秒；
 *   别的整秒数跟着今天已学走，60 就是一分钟一圈；带小数的从出现那一刻开始。
 */
export type Value =
  | Num
  | { by: 'minute' | 'hour' | 'halfday' | 'progress'; keys?: Keys }
  | { every: number; keys: Keys; ease?: Curve };

/** 能跟着状态变的都在这里 */
export interface Look {
  /* 放在哪：离父层四边多远。左右都不写就居中，上下同理；父层在排队（写了 gap）时按顺序挨着放 */
  left?: number;
  right?: number;
  top?: number;
  bottom?: number;
  width?: number;
  height?: number;
  /** 里面的图层从左到右排队，彼此隔多远；pad 是两头留多少 */
  gap?: number;
  pad?: [left: number, right: number];
  /** 排队时到下一个隔多远，不写就是 gap */
  after?: number;

  /* 长什么样 */
  fill?: Paint;
  /** 圆角；比一半高还大就是半圆头；50% 是椭圆；四个数是左上、右上、右下、左下 */
  radius?: number | '50%' | [number, number, number, number];
  shadow?: string;
  /** 里面的图层超出这一层的部分不显示 */
  clip?: boolean;
  /** 左边或右边的一段渐隐，写多宽 */
  fade?: { left?: Num; right?: Num };
  /** 墨色：这一层和里面的字、图标用什么颜色 */
  ink?: Color;

  /* 画的是图形时（不写就是方框） */
  /** 只用 M L C Z 和绝对坐标 */
  path?: string;
  /** 以这一层正中为圆心的圆，写半径；从 12 点起顺时针 */
  circle?: number;
  /** 图形的坐标是按多大的画布写的，整体缩放到这一层的大小；不写就是 1:1 */
  box?: number;
  stroke?: Color;
  thick?: number;
  cap?: 'round';
  /** 只画线的哪一段，0 ~ 1 */
  trim?: [Value, Value];

  /* 动 */
  opacity?: Value;
  x?: Value;
  y?: Value;
  scale?: Value;
  scaleX?: Value;
  rotate?: Value;
  /** 缩放、旋转围着哪里，占自己宽高的几成；不写是正中 */
  origin?: [number, number];
}

/** 位置和大小的变化都用 move，其余的能单独指定快慢 */
export type Eased = Exclude<
  keyof Look,
  'left' | 'right' | 'top' | 'bottom' | 'width' | 'height' | 'gap' | 'pad' | 'after'
>;

export interface Layer extends Look {
  /** 条件不成立就没有这一层，也不占地方 */
  if?: Condition;
  /** 拿 parts 里的一层当底子，这里写的盖上去（when 接在后面） */
  use?: string;
  /** 这一层和里面的字显示哪个读数；这个读数是空的就没有这一层 */
  show?: Show;
  /** 这一层是字 */
  text?: {
    size: number;
    /** 行高，几个字高，不写是 1.3 */
    line?: number;
    /** 固定的字，不写就显示 show 指定的读数 */
    words?: string;
    /** 某个字往上提多少，几个字高 */
    lift?: Record<string, number>;
  } & Partial<Font>;
  /** 照样画很多份：每份往旁边挪 x，铺满父层；或一共 count 份，每份转 rotate 度 */
  repeat?: { x: number } | { rotate: number; count: number };
  /** 从上往下，条件成立的一条条叠上去；with 是切到这一条时用的过渡 */
  when?: { if: Condition; set: Look; with?: Partial<Record<Eased, string>> }[];
  /** 哪一项用哪种过渡，不写就用默认的 look / move */
  ease?: Partial<Record<Eased, string>>;
  change?: Change;
  /** 点它做什么 */
  tap?: 'toggle';
  /**
   * 在主窗口里能拖着它调时间。会转的绕着自己的中心转，按下时抓离鼠标方向最近的那根；
   * 写了 within 的，离中心这么近就先抓它。不转的上下拖
   */
  grab?: Unit | { unit: Unit; within: number };
  children?: Layer[];
}

/**
 * 换字时怎么动：把这一层的旧画面和新画面拿来做动作。数字变小时上下镜像着播。
 * 滚动、翻页都是它写出来的。
 */
export interface Change {
  /** 每一位单独动；不写就是整层一起 */
  each?: 'char';
  /** 动的时候上下两头渐隐，占高的几成 */
  fade?: number;
  /** 多远看过来，配合 turn 有立体感 */
  perspective?: number;
  /** false：只在动的时候出现 */
  rest?: boolean;
  /** 先写的在下面 */
  parts: ChangePart[];
}
export interface ChangePart {
  show: 'old' | 'new';
  /** 只要上半截或下半截 */
  half?: 'top' | 'bottom';
  /** 从第几秒到第几秒，只在这段时间出现 */
  time: [from: number, to: number];
  ease?: Curve;
  /** 从哪到哪。turn 是绕横轴翻多少度；shade 是变暗多少，0 ~ 1 */
  y?: [Num, Num];
  opacity?: [number, number];
  turn?: [number, number];
  shade?: [number, number];
}

//! 皮肤数据的样子，和网页播放器读的是同一份 JSON，每一项的意思见 `format.ts`。
//! 多写、写错的键都读不进来。

use std::collections::{BTreeMap, HashMap};

use serde::Deserialize;
use serde::de::Error;
use serde_json::{Map, Value as Json};

use super::motion::{Curve, Timing};

/// 分浅色、深色两套的值；两套一样就只写一个
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum Themed<T> {
    Both { light: T, dark: T },
    One(T),
}

impl<T> Themed<T> {
    pub fn get(&self, dark: bool) -> &T {
        match self {
            Self::Both { light, .. } if !dark => light,
            Self::Both { dark, .. } => dark,
            Self::One(value) => value,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Skin {
    format: u8,
    /// 菜单里显示的名字
    pub name: String,
    /// 列出来时排在第几，没写的排在后面
    #[serde(default = "last")]
    pub order: u8,
    /// 能不能用在悬浮窗里
    #[serde(default)]
    pub float: bool,
    /// 在主窗口里放大几倍，原生的画面用不上
    #[serde(default)]
    #[allow(dead_code)]
    main: Option<f32>,
    pub font: Font,
    #[serde(default)]
    pub options: BTreeMap<String, Choice>,
    pub colors: HashMap<String, Themed<String>>,
    #[serde(default)]
    pub shadows: HashMap<String, Themed<Vec<Shadow>>>,
    pub timings: HashMap<String, Timing>,
    #[serde(default)]
    pub parts: HashMap<String, Layer>,
    pub root: Layer,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Choice {
    /// 菜单里显示的名字
    pub label: String,
    /// 设置页里的说明
    #[serde(default)]
    #[allow(dead_code)]
    hint: Option<String>,
    default: Json,
    /// 能选的几个值和名字；没写就是开关
    #[serde(default)]
    pub choices: Vec<(String, String)>,
}

fn last() -> u8 {
    u8::MAX
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Family {
    Display,
    Body,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Font {
    pub family: Family,
    pub weight: u16,
    #[serde(default)]
    pub spacing: f32,
}

/// 横移、下移、模糊、外扩、颜色
pub type Shadow = (f32, f32, f32, f32, String);

/// 纯色，或渐变
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(untagged)]
pub enum Paint {
    Flat(String),
    Gradient { to: Way, stops: Vec<Stop> },
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Way {
    Bottom,
    Out,
}
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(untagged)]
pub enum Stop {
    At(f32, String),
    Even(String),
}

/// 定值：几个逻辑像素，加上自己宽（高）的几成
#[derive(Debug, Clone, Copy, Default, PartialEq, Deserialize)]
#[serde(try_from = "Json")]
pub struct Num {
    pub px: f32,
    pub part: f32,
}

impl TryFrom<Json> for Num {
    type Error = String;
    fn try_from(json: Json) -> Result<Self, String> {
        let percent = |s: &str| s.strip_suffix('%')?.parse::<f32>().ok();
        match &json {
            Json::Number(n) => n.as_f64().map(|v| Self {
                px: v as f32,
                part: 0.0,
            }),
            Json::String(s) => percent(s).map(|v| Self {
                px: 0.0,
                part: v / 100.0,
            }),
            _ => None,
        }
        .ok_or_else(|| format!("不是数，也不是百分比：{json}"))
    }
}

/// 途中的几个值，都带着走到几成
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(from = "Vec<Key>")]
pub struct Keys(pub Vec<(f32, Num)>);

#[derive(Deserialize)]
#[serde(untagged)]
enum Key {
    At(f32, Num),
    Even(Num),
}

impl From<Vec<Key>> for Keys {
    fn from(keys: Vec<Key>) -> Self {
        let last = keys.len().saturating_sub(1).max(1) as f32;
        let place = |(i, key)| match key {
            Key::At(at, value) => (at, value),
            Key::Even(value) => (i as f32 / last, value),
        };
        Self(keys.into_iter().enumerate().map(place).collect())
    }
}

impl Default for Keys {
    fn default() -> Self {
        let num = |px| Num { px, part: 0.0 };
        Self(vec![(0.0, num(0.0)), (1.0, num(1.0))])
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum By {
    Minute,
    Hour,
    Halfday,
    Progress,
}

/// 会动的值
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub enum Value {
    Still(Num),
    By {
        by: By,
        #[serde(default)]
        keys: Keys,
    },
    Every {
        every: f32,
        keys: Keys,
        #[serde(default)]
        ease: Curve,
    },
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(try_from = "Json")]
pub struct Radius(pub [Num; 4]);

impl TryFrom<Json> for Radius {
    type Error = String;
    fn try_from(json: Json) -> Result<Self, String> {
        match json {
            Json::Array(_) => serde_json::from_value(json)
                .map(Self)
                .map_err(|e| e.to_string()),
            _ => Num::try_from(json).map(|all| Self([all; 4])),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Fade {
    pub left: Num,
    pub right: Num,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Cap {
    Round,
}

/// 每一项写三样：字段名、它在 `ease` 里的名字、类型
macro_rules! look {
    ($($field:ident $prop:ident: $type:ty,)*) => {
        /// 能跟着状态变的都在这里，没写的是 None
        #[derive(Debug, Clone, Default, PartialEq, Deserialize)]
        #[serde(default, deny_unknown_fields, rename_all = "camelCase")]
        pub struct Look { $(pub $field: Option<$type>,)* }

        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize)]
        #[serde(rename_all = "camelCase")]
        pub enum Prop { $($prop,)* }

        impl Prop {
            pub const ALL: &[Self] = &[$(Self::$prop,)*];
        }

        impl Look {
            pub fn has(&self, prop: Prop) -> bool {
                match prop { $(Prop::$prop => self.$field.is_some(),)* }
            }
            /// 把 `over` 里写了的盖上来
            pub fn cover(&mut self, over: &Self) {
                $(if over.$field.is_some() { self.$field.clone_from(&over.$field); })*
            }
        }
    };
}

look! {
    left Left: f32,
    right Right: f32,
    top Top: f32,
    bottom Bottom: f32,
    width Width: f32,
    height Height: f32,
    gap Gap: f32,
    pad Pad: [f32; 2],
    after After: f32,
    fill Fill: Paint,
    radius Radius: Radius,
    shadow Shadow: String,
    clip Clip: bool,
    fade Fade: Fade,
    ink Ink: String,
    path Path: String,
    circle Circle: f32,
    r#box Box: f32,
    stroke Stroke: String,
    thick Thick: f32,
    cap Cap: Cap,
    trim Trim: [Value; 2],
    opacity Opacity: Value,
    x X: Value,
    y Y: Value,
    scale Scale: Value,
    scale_x ScaleX: Value,
    rotate Rotate: Value,
    origin Origin: [f32; 2],
}

/// 一层：样子（能跟着状态变的）和其余的
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(try_from = "Map<String, Json>")]
pub struct Layer {
    pub look: Look,
    pub own: Own,
}

impl TryFrom<Map<String, Json>> for Layer {
    type Error = serde_json::Error;
    fn try_from(map: Map<String, Json>) -> Result<Self, serde_json::Error> {
        let known = |key: &str| serde_json::from_value::<Prop>(key.into()).is_ok();
        let (look, own) = map.into_iter().partition(|(key, _)| known(key));
        Ok(Self {
            look: serde_json::from_value(Json::Object(look))?,
            own: serde_json::from_value(Json::Object(own))?,
        })
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Own {
    pub r#if: Option<String>,
    pub r#use: Option<String>,
    pub show: Option<Show>,
    pub text: Option<Text>,
    pub repeat: Option<Repeat>,
    pub when: Vec<When>,
    pub ease: HashMap<Prop, String>,
    pub change: Option<Change>,
    pub tap: Option<Tap>,
    #[allow(dead_code)]
    pub grab: Option<Grab>,
    pub children: Vec<Layer>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Show {
    Clock,
    Hm,
    Hh,
    H,
    Mm,
    Ss,
    Sign,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Text {
    pub size: f32,
    #[serde(default = "line_height")]
    pub line: f32,
    pub words: Option<String>,
    #[serde(default)]
    pub lift: HashMap<char, f32>,
    pub family: Option<Family>,
    pub weight: Option<u16>,
    pub spacing: Option<f32>,
}
fn line_height() -> f32 {
    1.3
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub enum Repeat {
    Row { x: f32 },
    Turn { rotate: f32, count: u32 },
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct When {
    pub r#if: String,
    pub set: Look,
    #[serde(default)]
    pub with: HashMap<Prop, String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Tap {
    Toggle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Unit {
    Hour,
    Minute,
    Second,
}

/// 主窗口里能拖着调哪个数；悬浮窗用不上，只认得就行
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
#[allow(dead_code)]
pub enum Grab {
    Any(Unit),
    Near { unit: Unit, within: f32 },
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Change {
    pub each: Option<Each>,
    #[serde(default)]
    pub fade: f32,
    pub perspective: Option<f32>,
    #[serde(default = "yes")]
    pub rest: bool,
    pub parts: Vec<Part>,
}
fn yes() -> bool {
    true
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Each {
    Char,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Part {
    pub show: Side,
    pub half: Option<Half>,
    pub time: [f32; 2],
    #[serde(default)]
    pub ease: Curve,
    pub y: Option<[Num; 2]>,
    pub opacity: Option<[f32; 2]>,
    pub turn: Option<[f32; 2]>,
    pub shade: Option<[f32; 2]>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Side {
    Old,
    New,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Half {
    Top,
    Bottom,
}

impl Skin {
    /// 读一份皮肤。写错了返回哪里错了
    pub fn read(json: &str) -> serde_json::Result<Self> {
        let skin: Self = serde_json::from_str(json)?;
        match skin.format {
            1 => Ok(skin),
            other => Err(Error::custom(format!("不认识的皮肤格式：{other}"))),
        }
    }

    /// 选项现在各是什么：`saved` 里存过、又认得的用存的，其余用默认的
    pub fn choose(&self, saved: &BTreeMap<String, Json>) -> BTreeMap<String, Json> {
        let value = |name: &str, option: &Choice| {
            let known = |value: &&Json| match &option.choices[..] {
                [] => value.is_boolean(),
                choices => choices.iter().any(|(choice, _)| *value == choice),
            };
            saved
                .get(name)
                .filter(known)
                .unwrap_or(&option.default)
                .clone()
        };
        let all = self.options.iter();
        all.map(|(name, option)| (name.clone(), value(name, option)))
            .collect()
    }

    /// 展开 `use`：拿部件当底子，自己写的盖上去，`when` 接在后面
    pub fn expand(&self, layer: &Layer) -> Layer {
        let base = layer.own.r#use.as_ref().map(|name| {
            let part = self.parts.get(name);
            self.expand(part.unwrap_or_else(|| panic!("没有这个部件：{name}")))
        });
        let mut out = base.unwrap_or_default();
        out.look.cover(&layer.look);
        let own = &layer.own;
        let into = &mut out.own;
        into.r#if = own.r#if.clone().or(into.r#if.take());
        into.show = own.show.or(into.show);
        into.text = own.text.clone().or(into.text.take());
        into.repeat = own.repeat.or(into.repeat);
        into.change = own.change.clone().or(into.change.take());
        into.tap = own.tap.or(into.tap);
        into.when.extend_from_slice(&own.when);
        into.ease.extend(own.ease.clone());
        if !own.children.is_empty() {
            into.children = own
                .children
                .iter()
                .map(|child| self.expand(child))
                .collect();
        }
        out
    }
}

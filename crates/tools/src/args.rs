//! Pedaços de argumento que várias ferramentas usam.

use std::path::PathBuf;

use std::fmt;
use std::marker::PhantomData;

use serde::de::value::MapAccessDeserializer;
use serde::de::{MapAccess, Visitor};
use serde::{Deserialize, Deserializer};
use vereda_domain::{ElementId, Point, TypedText};
use vereda_platform::{MouseButton, is_network_path};

/// Referência a um elemento do retrato, escrita como `e12`.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(try_from = "String")]
pub(crate) struct ElementRef(pub ElementId);

impl TryFrom<String> for ElementRef {
    type Error = &'static str;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        text.strip_prefix('e')
            .and_then(|number| number.parse().ok())
            .and_then(ElementId::new)
            .map(Self)
            .ok_or("referência de elemento deve ser como e12")
    }
}

/// Só aceita um objeto. O `derive` do `serde` aceitaria também uma lista com os
/// campos em ordem, que a política leria de outro jeito.
fn object<'de, D, T>(from: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    struct Object<T>(PhantomData<T>);

    impl<'de, T: Deserialize<'de>> Visitor<'de> for Object<T> {
        type Value = T;

        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("um objeto")
        }

        fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<T, A::Error> {
            T::deserialize(MapAccessDeserializer::new(map))
        }
    }

    from.deserialize_map(Object(PhantomData))
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct PointArg {
    pub x: i32,
    pub y: i32,
}

impl<'de> Deserialize<'de> for PointArg {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Fields {
            x: i32,
            y: i32,
        }
        object(from).map(|Fields { x, y }| Self { x, y })
    }
}

impl From<PointArg> for Point {
    fn from(point: PointArg) -> Self {
        Point {
            x: point.x,
            y: point.y,
        }
    }
}

/// Um elemento ou um ponto, nunca os dois.
#[derive(Debug, Clone, Copy)]
pub(crate) struct TargetArg {
    pub on: Option<ElementRef>,
    pub at: Option<PointArg>,
}

impl<'de> Deserialize<'de> for TargetArg {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Fields {
            on: Option<ElementRef>,
            at: Option<PointArg>,
        }
        object(from).map(|Fields { on, at }| Self { on, at })
    }
}

pub(crate) fn exactly_one(
    on: Option<ElementRef>,
    at: Option<PointArg>,
) -> Result<(), &'static str> {
    (on.is_some() != at.is_some())
        .then_some(())
        .ok_or("informe `on` ou `at`, um dos dois")
}

#[derive(Debug, Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Button {
    #[default]
    Left,
    Right,
    Middle,
}

impl From<Button> for MouseButton {
    fn from(button: Button) -> Self {
        match button {
            Button::Left => MouseButton::Left,
            Button::Right => MouseButton::Right,
            Button::Middle => MouseButton::Middle,
        }
    }
}

pub(crate) fn typed<'de, D: Deserializer<'de>>(from: D) -> Result<TypedText, D::Error> {
    String::deserialize(from).map(TypedText::new)
}

pub(crate) fn require(ok: bool, message: &'static str) -> Result<(), &'static str> {
    ok.then_some(()).ok_or(message)
}

pub(crate) fn absolute(path: &std::path::Path) -> Result<(), &'static str> {
    require(
        !is_network_path(path),
        "caminhos de rede e de dispositivo não são aceitos",
    )?;
    require(path.is_absolute(), "use um caminho absoluto")
}

pub(crate) fn absolute_all(paths: &[PathBuf]) -> Result<(), &'static str> {
    paths.iter().try_for_each(|path| absolute(path))
}

/// O que um app pode tratar como Enter.
pub(crate) const LINE_BREAKS: [char; 4] = ['\n', '\r', '\u{2028}', '\u{2029}'];

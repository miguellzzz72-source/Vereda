//! O que os argumentos dizem que a ação fará.
//!
//! A decisão lê os próprios argumentos que serão executados, e não um resumo
//! feito por quem chama. Os formatos espelham os de `vereda-tools`: um campo que
//! não existe aqui torna a ação ilegível, e ação ilegível é recusada.

use std::fmt;

use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use vereda_domain::{ElementId, Hotkey, Point, ToolName, WebUrl, WindowId};

use crate::args::{ActionArgs, ArgsError};

/// Um lugar na tela, como o modelo o escreveu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    Element(ElementId),
    Point(Point),
}

/// O que `control_window` vai fazer com a janela.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WindowOperation {
    Focus,
    Minimize,
    Maximize,
    Restore,
    Close,
}

/// Botão usado num clique.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClickButton {
    #[default]
    Left,
    Right,
    Middle,
}

/// Mais pontos que isto num desenho são recusados, como em `vereda-tools`.
const MAX_POINTS: usize = 2_048;

/// Os argumentos em forma tipada, só com o que importa para decidir.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct CallDetails {
    /// Onde a ação começa. Vazio quando ela vai para o foco ou para a janela.
    pub place: Option<Place>,
    /// Onde mais o botão do mouse passa: fim de um arrasto, resto dos traços.
    pub path: Vec<Place>,
    pub button: ClickButton,
    /// Clique duplo ou triplo, que costuma abrir o que está no lugar.
    pub multi_click: bool,
    /// Janela citada nos argumentos, que pode não ser a janela-alvo.
    pub window: Option<WindowId>,
    pub hotkey: Option<Hotkey>,
    pub window_operation: Option<WindowOperation>,
    /// Aperta Enter depois de digitar.
    pub submits: bool,
    /// Cola na janela da frente depois de copiar.
    pub pastes: bool,
    /// O texto tem Enter, Tab ou outro caractere que vira tecla.
    pub types_control_keys: bool,
    /// O que será digitado ou copiado. Pode ter dados do usuário.
    pub text: String,
    pub url: Option<WebUrl>,
    /// Caminhos ou nome de app.
    pub names: Vec<String>,
}

impl fmt::Debug for CallDetails {
    /// Textos, endereços e caminhos ficam de fora.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CallDetails")
            .field("place", &self.place)
            .field("button", &self.button)
            .field("multi_click", &self.multi_click)
            .field("window", &self.window)
            .field("hotkey", &self.hotkey)
            .field("window_operation", &self.window_operation)
            .field("submits", &self.submits)
            .field("pastes", &self.pastes)
            .finish_non_exhaustive()
    }
}

impl CallDetails {
    /// Lê os argumentos da ferramenta. Falta, sobra ou tipo errado são erro.
    pub fn read(tool: ToolName, args: &ActionArgs) -> Result<Self, ArgsError> {
        let mut out = Self::default();
        match tool {
            ToolName::Click => {
                let click: ClickArgs = parse(args)?;
                out.place = Some(one_of(click.on, click.at)?);
                out.button = click.button;
                out.multi_click = click.count.is_some_and(|count| count > 1);
            }
            ToolName::Scroll => {
                let scroll: ScrollArgs = parse(args)?;
                out.place = match (scroll.on, scroll.at) {
                    (None, None) => None,
                    (on, at) => Some(one_of(on, at)?),
                };
            }
            ToolName::SetToggle => {
                let toggle: ToggleArgs = parse(args)?;
                out.place = Some(element(&toggle.on)?);
            }
            ToolName::SelectOption => {
                let select: SelectArgs = parse(args)?;
                out.place = Some(element(&select.on)?);
            }
            ToolName::Drag => {
                let drag: DragArgs = parse(args)?;
                out.place = Some(one_of(drag.from.on, drag.from.at)?);
                out.path = vec![one_of(drag.to.on, drag.to.at)?];
            }
            ToolName::Draw => {
                let draw: DrawArgs = parse(args)?;
                if draw.strokes.iter().map(Vec::len).sum::<usize>() > MAX_POINTS {
                    return Err(ArgsError);
                }
                let mut points = draw.strokes.into_iter().flatten().map(PointArg::place);
                out.place = Some(points.next().ok_or(ArgsError)?);
                out.path = points.collect();
            }
            ToolName::TypeText => {
                let typing: TypeArgs = parse(args)?;
                out.place = typing.into.as_deref().map(element).transpose()?;
                out.submits = typing.submit;
                out.types_control_keys = has_control_keys(&typing.text);
                out.text = typing.text;
            }
            ToolName::PressKeys => {
                let press: PressArgs = parse(args)?;
                out.hotkey = Some(press.keys);
            }
            ToolName::HoldKey => {
                let hold: HoldArgs = parse(args)?;
                // Um modificador sozinho não é um atalho: fica sem tecla e pergunta.
                out.hotkey = hold.key.parse().ok();
            }
            ToolName::WriteClipboard => {
                let write: WriteArgs = parse(args)?;
                out.pastes = write.paste;
                out.types_control_keys = has_control_keys(&write.text);
                out.text = write.text;
            }
            ToolName::CopyFiles => {
                let copy: CopyArgs = parse(args)?;
                out.pastes = copy.paste;
                out.names = copy.paths;
            }
            ToolName::LaunchApp => out.names = vec![parse::<LaunchArgs>(args)?.name],
            ToolName::OpenPath => out.names = vec![parse::<PathArgs>(args)?.path],
            ToolName::ListFiles => out.names = vec![parse::<ListArgs>(args)?.folder],
            ToolName::OpenUrl => {
                let open: UrlArgs = parse(args)?;
                out.url = Some(open.url);
            }
            ToolName::ControlWindow => {
                let control: ControlArgs = parse(args)?;
                out.window = control.window.map(WindowId);
                out.window_operation = Some(control.action);
            }
            ToolName::Chess => {
                let _: ChessArgs = parse(args)?;
            }
            // Não agem sobre um alvo nem têm argumento que mude o risco.
            ToolName::ReadClipboard
            | ToolName::ListWindows
            | ToolName::ListTabs
            | ToolName::FocusTab
            | ToolName::CaptureScreen
            | ToolName::CaptureRegion
            | ToolName::Wait
            | ToolName::Inspect
            | ToolName::Finish => {}
        }
        Ok(out)
    }
}

fn parse<T: DeserializeOwned>(args: &ActionArgs) -> Result<T, ArgsError> {
    serde_json::from_str(args.canonical()).map_err(|_| ArgsError)
}

fn element(text: &str) -> Result<Place, ArgsError> {
    text.strip_prefix('e')
        .and_then(|number| number.parse().ok())
        .and_then(ElementId::new)
        .map(Place::Element)
        .ok_or(ArgsError)
}

fn one_of(on: Option<String>, at: Option<PointArg>) -> Result<Place, ArgsError> {
    match (on, at) {
        (Some(on), None) => element(&on),
        (None, Some(at)) => Ok(at.place()),
        _ => Err(ArgsError),
    }
}

/// Enter e Tab agem sobre a janela em vez de escrever.
fn has_control_keys(text: &str) -> bool {
    text.contains(|c: char| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PointArg {
    x: i32,
    y: i32,
}

impl PointArg {
    fn place(self) -> Place {
        Place::Point(Point {
            x: self.x,
            y: self.y,
        })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EndArgs {
    on: Option<String>,
    at: Option<PointArg>,
}

/// Campos marcados como `Value` não mudam a decisão, mas precisam ser conhecidos.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ClickArgs {
    on: Option<String>,
    at: Option<PointArg>,
    #[serde(default)]
    button: ClickButton,
    count: Option<u8>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ScrollArgs {
    on: Option<String>,
    at: Option<PointArg>,
    #[serde(rename = "dx")]
    _dx: Option<Value>,
    #[serde(rename = "dy")]
    _dy: Option<Value>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ChessArgs {
    #[serde(rename = "do")]
    _do: Option<Value>,
    #[serde(rename = "move")]
    _move: Option<Value>,
    #[serde(rename = "fen")]
    _fen: Option<Value>,
    #[serde(rename = "bottom")]
    _bottom: Option<Value>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ToggleArgs {
    on: String,
    #[serde(rename = "checked")]
    _checked: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SelectArgs {
    on: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DragArgs {
    from: EndArgs,
    to: EndArgs,
    #[serde(rename = "button")]
    _button: Option<Value>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DrawArgs {
    strokes: Vec<Vec<PointArg>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TypeArgs {
    into: Option<String>,
    text: String,
    #[serde(default)]
    submit: bool,
    #[serde(default, rename = "replace")]
    _replace: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PressArgs {
    keys: Hotkey,
    #[serde(rename = "repeat")]
    _repeat: Option<Value>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct HoldArgs {
    key: String,
    #[serde(rename = "ms")]
    _ms: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WriteArgs {
    text: String,
    #[serde(default)]
    paste: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CopyArgs {
    paths: Vec<String>,
    #[serde(default)]
    paste: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LaunchArgs {
    name: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PathArgs {
    path: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ListArgs {
    folder: String,
    #[serde(rename = "query")]
    _query: Option<Value>,
    #[serde(rename = "limit")]
    _limit: Option<Value>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UrlArgs {
    url: WebUrl,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ControlArgs {
    action: WindowOperation,
    window: Option<u64>,
}

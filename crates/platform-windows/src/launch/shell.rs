//! Conversa com o shell do Windows: apps instalados, atalhos e abertura.
//!
//! Tudo aqui roda numa thread curta com COM iniciado ([`Com`]).

use std::marker::PhantomData;
use std::path::{Path, PathBuf};

use vereda_platform::PlatformError;
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Storage::FileSystem::WIN32_FIND_DATAW;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoCreateInstance,
    CoInitializeEx, CoTaskMemFree, CoUninitialize, IPersistFile, STGM_READ,
};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    ASSOCF, ASSOCF_INIT_IGNOREUNKNOWN, ASSOCF_IS_PROTOCOL, ASSOCSTR, ASSOCSTR_EXECUTABLE,
    ASSOCSTR_FRIENDLYAPPNAME, AssocQueryStringW, BHID_EnumItems, FOLDERID_AppsFolder,
    IEnumShellItems, IShellItem, IShellItem2, IShellLinkW, KF_FLAG_DEFAULT, SEE_MASK_FLAG_NO_UI,
    SEE_MASK_IDLIST, SEE_MASK_INVOKEIDLIST, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW,
    SHGetIDListFromObject, SHGetKnownFolderItem, SHGetNameFromIDList, SHParseDisplayName, SIGDN,
    SIGDN_FILESYSPATH, SIGDN_NORMALDISPLAY, SIGDN_PARENTRELATIVEPARSING, SLGP_RAWPATH,
    ShellExecuteExW, ShellLink,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{GUID, HSTRING, Interface, PCWSTR, PWSTR};

use crate::bounded::Ticket;
use crate::failure::during;

const MAX_APPS: usize = 5_000;
/// `PKEY_Link_TargetParsingPath`.
const LINK_TARGET: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0xb9b4b3fc_2b51_4a42_b5d8_324146afcf25),
    pid: 2,
};
/// `PKEY_Link_Arguments`.
const LINK_ARGUMENTS: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0x436f2667_14e2_4feb_b30a_146c53b5b674),
    pid: 100,
};

/// COM iniciado nesta thread, como o shell exige.
pub(super) struct Com {
    started: bool,
    _thread: PhantomData<*const ()>,
}

impl Com {
    pub(super) fn start() -> Self {
        // SAFETY: a thread é nossa e curta; `drop` faz o par da chamada.
        let result =
            unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
        Self {
            started: result.is_ok(),
            _thread: PhantomData,
        }
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        if self.started {
            // SAFETY: desfaz o `CoInitializeEx` bem-sucedido desta thread.
            unsafe { CoUninitialize() };
        }
    }
}

/// Texto alocado pelo COM, liberado ao sair de escopo.
fn take(text: PWSTR) -> Option<String> {
    if text.is_null() {
        return None;
    }
    // SAFETY: o COM devolve um texto terminado em zero que passa a ser nosso; ele é
    // copiado e liberado uma única vez.
    unsafe {
        let copy = text.to_string().ok();
        CoTaskMemFree(Some(text.0.cast_const().cast()));
        copy
    }
}

/// Endereço interno do shell para um item exato.
pub(super) struct ItemId(*mut ITEMIDLIST);

impl ItemId {
    pub(super) fn of_path(path: &Path) -> Result<Self, PlatformError> {
        let mut id = std::ptr::null_mut();
        // SAFETY: `id` recebe uma lista nossa, liberada em `drop`.
        unsafe { SHParseDisplayName(&HSTRING::from(path.as_os_str()), None, &mut id, 0, None) }
            .map_err(during("o Windows não achou o item"))?;
        let item = Self(id);
        // Prova de que o shell não completou nem trocou o caminho.
        // Na forma final, porque o caminho pode ter pastas com nome curto.
        let same = item.path().is_some_and(|found| {
            let real = std::fs::canonicalize(path).ok();
            real.is_some() && std::fs::canonicalize(found).ok() == real
        });
        same.then_some(item).ok_or(PlatformError::UnsupportedAction)
    }
}

impl ItemId {
    fn path(&self) -> Option<String> {
        // SAFETY: a lista é válida enquanto `self` existir; o texto passa a ser nosso.
        take(unsafe { SHGetNameFromIDList(self.0, SIGDN_FILESYSPATH) }.ok()?)
    }
}

impl Drop for ItemId {
    fn drop(&mut self) {
        // SAFETY: a lista foi alocada pelo shell para nós; nulo é aceito.
        unsafe { CoTaskMemFree(Some(self.0.cast_const().cast())) };
    }
}

/// Um app como o menu Iniciar o conhece.
pub(super) struct App {
    pub(super) name: String,
    /// Identificador do app; é o que distingue dois com o mesmo nome.
    pub(super) id: String,
    item: IShellItem,
}

impl App {
    pub(super) fn target(&self) -> Option<String> {
        self.property(&LINK_TARGET)
    }

    pub(super) fn arguments(&self) -> Option<String> {
        self.property(&LINK_ARGUMENTS)
    }

    fn property(&self, key: &PROPERTYKEY) -> Option<String> {
        let item: IShellItem2 = self.item.cast().ok()?;
        // SAFETY: só lê uma propriedade; o texto devolvido passa a ser nosso.
        take(unsafe { item.GetString(key) }.ok()?).filter(|text| !text.is_empty())
    }

    pub(super) fn item_id(&self) -> Result<ItemId, PlatformError> {
        // SAFETY: devolve uma lista nova, que passa a ser nossa.
        unsafe { SHGetIDListFromObject(&self.item) }
            .map(ItemId)
            .map_err(during("o Windows não achou o app"))
    }
}

fn label(item: &IShellItem, form: SIGDN) -> Option<String> {
    // SAFETY: só lê o nome; o texto devolvido passa a ser nosso.
    take(unsafe { item.GetDisplayName(form) }.ok()?)
}

/// Todos os apps do menu Iniciar, inclusive os da loja.
pub(super) fn installed_apps() -> Result<Vec<App>, PlatformError> {
    // SAFETY: abre uma pasta virtual do shell só para leitura.
    let items: IEnumShellItems = unsafe {
        let folder: IShellItem = SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None)
            .map_err(during("falha ao abrir a lista de apps"))?;
        folder
            .BindToHandler(None, &BHID_EnumItems)
            .map_err(during("falha ao listar os apps"))?
    };
    let mut apps = Vec::new();
    while apps.len() < MAX_APPS {
        let mut next = [None];
        // SAFETY: pede um item por vez; `next` recebe a referência.
        let more = unsafe { items.Next(&mut next, None) };
        let [Some(item)] = next else { break };
        if more.is_err() {
            break;
        }
        let name = label(&item, SIGDN_NORMALDISPLAY);
        let id = label(&item, SIGDN_PARENTRELATIVEPARSING);
        if let (Some(name), Some(id)) = (name, id) {
            apps.push(App { name, id, item });
        }
    }
    Ok(apps)
}

/// Para onde um `.lnk` aponta.
pub(super) struct Link {
    pub(super) target: PathBuf,
    pub(super) arguments: String,
}

/// Lê o atalho sem procurar o destino: a busca do Windows poderia ir à rede.
pub(super) fn read_link(path: &Path) -> Result<Link, PlatformError> {
    let failed = "falha ao ler o atalho";
    let mut target = [0u16; 1024];
    let mut arguments = [0u16; 4096];
    let mut unused = WIN32_FIND_DATAW::default();
    // SAFETY: o objeto é criado e usado só nesta thread; o sistema escreve no máximo
    // o tamanho de cada buffer.
    unsafe {
        let link: IShellLinkW =
            CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).map_err(during(failed))?;
        let file: IPersistFile = link.cast().map_err(during(failed))?;
        file.Load(&HSTRING::from(path.as_os_str()), STGM_READ)
            .map_err(during(failed))?;
        // Atalhos para itens virtuais não têm caminho: o texto fica vazio.
        let _ = link.GetPath(&mut target, &mut unused, SLGP_RAWPATH.0.cast_unsigned());
        link.GetArguments(&mut arguments).map_err(during(failed))?;
    }
    let text = |buffer: &[u16]| {
        let end = buffer.iter().position(|c| *c == 0).unwrap_or(buffer.len());
        String::from_utf16_lossy(&buffer[..end])
    };
    Ok(Link {
        target: PathBuf::from(expand(&text(&target))),
        arguments: text(&arguments),
    })
}

/// Troca `%NOME%` pelas variáveis deste processo; o que não existe fica como está.
fn expand(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('%') {
        out.push_str(before);
        let known = after
            .split_once('%')
            .and_then(|(name, tail)| Some((std::env::var(name).ok()?, tail)));
        if let Some((value, tail)) = known {
            out.push_str(&value);
            rest = tail;
        } else {
            out.push('%');
            rest = after;
        }
    }
    out + rest
}

fn association(flags: ASSOCF, what: ASSOCSTR, key: &str) -> Option<String> {
    let mut buffer = [0u16; 1024];
    let mut length = 1024u32;
    // SAFETY: ponteiro e tamanho descrevem `buffer`.
    let result = unsafe {
        AssocQueryStringW(
            flags,
            what,
            &HSTRING::from(key),
            None,
            Some(PWSTR(buffer.as_mut_ptr())),
            &mut length,
        )
    };
    let end = buffer.iter().position(|c| *c == 0)?;
    (result.is_ok() && end > 0).then(|| String::from_utf16_lossy(&buffer[..end]))
}

/// Nomes do programa que abre uma extensão (`.kdbx`) ou um protocolo (`https`).
pub(super) fn handlers_of(key: &str) -> Vec<String> {
    let flags = if key.starts_with('.') {
        ASSOCF_INIT_IGNOREUNKNOWN
    } else {
        ASSOCF_IS_PROTOCOL
    };
    [ASSOCSTR_EXECUTABLE, ASSOCSTR_FRIENDLYAPPNAME]
        .into_iter()
        .filter_map(|what| association(flags, what, key))
        .collect()
}

fn execute(mut info: SHELLEXECUTEINFOW, ticket: &Ticket) -> Result<(), PlatformError> {
    info.cbSize = u32::try_from(size_of::<SHELLEXECUTEINFOW>()).unwrap_or_default();
    // Sem parâmetros e sem verbo: é o mesmo que um clique duplo. O aviso de arquivo
    // baixado da internet e o pedido de administrador continuam aparecendo.
    info.fMask |= SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI;
    info.nShow = SW_SHOWNORMAL.0;
    ticket.begin()?;
    // SAFETY: `info` está completa e os ponteiros dela vivem em quem chamou.
    unsafe { ShellExecuteExW(&mut info) }.map_err(during("o Windows não abriu o item"))
}

/// Abre o item exato. Com um texto, o shell poderia escolher `pasta.exe` ao abrir
/// `pasta`.
pub(super) fn open_item(
    item: &ItemId,
    folder: Option<&Path>,
    ticket: &Ticket,
) -> Result<(), PlatformError> {
    let folder = folder.map(|folder| HSTRING::from(folder.as_os_str()));
    let info = SHELLEXECUTEINFOW {
        // Itens virtuais, como apps da loja, só abrem pelo menu de contexto.
        fMask: if folder.is_some() {
            SEE_MASK_IDLIST
        } else {
            SEE_MASK_INVOKEIDLIST
        },
        lpIDList: item.0.cast(),
        lpDirectory: folder
            .as_ref()
            .map_or(PCWSTR::null(), |folder| PCWSTR(folder.as_ptr())),
        ..Default::default()
    };
    execute(info, ticket)
}

/// `url` precisa ter passado por `names::safe_url`.
pub(super) fn open_url(url: &str, ticket: &Ticket) -> Result<(), PlatformError> {
    let url = HSTRING::from(url);
    let info = SHELLEXECUTEINFOW {
        lpFile: PCWSTR(url.as_ptr()),
        ..Default::default()
    };
    execute(info, ticket)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn variaveis_sao_trocadas_so_quando_existem() {
        let root = std::env::var("SystemRoot").unwrap();
        assert_eq!(expand(r"%SystemRoot%\x"), format!(r"{root}\x"));
        assert_eq!(expand("100% %NAO_EXISTE_1% x"), "100% %NAO_EXISTE_1% x");
        assert_eq!(expand(""), "");
    }

    #[test]
    fn a_lista_de_apps_instalados_nao_esta_vazia() {
        let _com = Com::start();
        let apps = installed_apps().unwrap();
        assert!(!apps.is_empty());
        assert!(apps.iter().any(|app| app.target().is_some()));
        assert!(apps[0].item_id().is_ok());
    }

    #[test]
    fn existe_um_programa_para_enderecos_web() {
        let _com = Com::start();
        assert!(!handlers_of("https").is_empty());
        assert!(handlers_of(".extensao-que-nao-existe").is_empty());
    }
}
